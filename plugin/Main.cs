using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Text;
using System.Text.Json;
using System.Windows.Input;
using Wox.Plugin;

namespace Needle.PowerToys;

// PowerToys loads a managed IPlugin. All indexing, monitoring and matching
// live in the same Rust executable used by the CLI and the benchmark.
public sealed class Main : IPlugin, IContextMenu, IDisposable
{
    private readonly object sync = new();
    private Process worker;
    private static readonly string Engine = Path.Combine(
        Path.GetDirectoryName(typeof(Main).Assembly.Location), "needle.exe");
    public string Name => "Needle";
    public string Description => "Find local files and folders by name with Needle.";

    public void Init(PluginInitContext context) { }

    private static Process Start()
    {
        var utf8 = new UTF8Encoding(false);
        var info = new ProcessStartInfo(Engine, "serve --live") {
            UseShellExecute = false, CreateNoWindow = true,
            RedirectStandardInput = true, RedirectStandardOutput = true,
            StandardInputEncoding = utf8, StandardOutputEncoding = utf8,
            WorkingDirectory = Path.GetDirectoryName(Engine)
        };
        return Process.Start(info) ?? throw new IOException("Needle could not start.");
    }

    private void Stop()
    {
        if (worker == null) return;
        try {
            worker.StandardInput.Close();
            if (!worker.WaitForExit(300)) worker.Kill();
        }
        catch (Exception ex) when (ex is IOException or InvalidOperationException or System.ComponentModel.Win32Exception) { }
        finally {
            worker.Dispose();
            worker = null;
        }
    }

    private static bool Open(string path, bool reveal)
    {
        try {
            if (!Path.IsPathFullyQualified(path) || (!File.Exists(path) && !Directory.Exists(path)))
                return false;
            var start = reveal
                ? new ProcessStartInfo(Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.Windows),
                    "explorer.exe"), "/select,\"" + path + "\"") { UseShellExecute = false }
                : new ProcessStartInfo(path) { UseShellExecute = true };
            Process.Start(start)?.Dispose();
            return true;
        }
        catch (Exception ex) when (ex is IOException or InvalidOperationException or System.ComponentModel.Win32Exception or UnauthorizedAccessException) {
            return false;
        }
    }

    private static Result Hint(string title, string subtitle) => new Result {
        Title = title, SubTitle = subtitle, IcoPath = "needle.png",
        Action = _ => false, Score = 0
    };

    private static List<Result> ReadPage(string json)
    {
        using var document = JsonDocument.Parse(json);
        var page = new List<Result>();
        foreach (var row in document.RootElement.GetProperty("hits").EnumerateArray()) {
            string path = row[0].GetString();
            bool directory = row[1].GetBoolean();
            if (string.IsNullOrEmpty(path)) continue;
            page.Add(new Result {
                Title = Path.GetFileName(path), SubTitle = path,
                ContextData = path, Score = 1000 - page.Count,
                Glyph = directory ? "\uE8B7" : "\uE7C3", FontFamily = "Segoe Fluent Icons",
                Action = context => Open(path, context.SpecialKeyState?.CtrlPressed == true)
            });
        }
        if (document.RootElement.GetProperty("refresh_recommended").GetBoolean())
            page.Add(Hint("Some file changes may be missing", "Run needle refresh to rebuild the index."));
        return page;
    }

    public List<Result> Query(Query query)
    {
        if (string.IsNullOrWhiteSpace(query.Search))
            return new() { Hint("Search with Needle", "Try a filename, folder:photos or ext:pdf report") };
        string term = query.Search.Replace('\r',' ').Replace('\n',' ').Trim();
        lock (sync) {
            // One retry for a replaced index or a previously closed process.
            for (int attempt = 0; attempt < 2; attempt++) {
                try {
                    worker ??= Start();
                    worker.StandardInput.WriteLine(term);
                    worker.StandardInput.Flush();
                    var pending = worker.StandardOutput.ReadLineAsync();
                    if (!pending.Wait(2000)) {
                        Stop();
                        return new() { Hint("Search timed out", "Try adding a more specific filename.") };
                    }
                    if (pending.Result != null) return ReadPage(pending.Result);
                }
                catch (Exception ex) when (ex is IOException or InvalidOperationException or
                    System.ComponentModel.Win32Exception or AggregateException or JsonException) { }
                Stop();
            }
            return new() { Hint("Needle could not read its index", "Check needle.exe and run needle index with your drive roots.") };
        }
    }

    public List<ContextMenuResult> LoadContextMenus(Result result)
    {
        if (result.ContextData is not string path) return new();
        return new() {
            new ContextMenuResult {
                Title = "Show in folder", Glyph = "\uE838", FontFamily = "Segoe Fluent Icons", PluginName = Name,
                AcceleratorKey = Key.Enter, AcceleratorModifiers = ModifierKeys.Control,
                Action = _ => Open(path, true)
            },
            new ContextMenuResult {
                Title = "Copy full path", Glyph = "\uE8C8", FontFamily = "Segoe Fluent Icons", PluginName = Name,
                AcceleratorKey = Key.C, AcceleratorModifiers = ModifierKeys.Control,
                Action = _ => {
                    try { System.Windows.Clipboard.SetText(path); return true; }
                    catch (System.Runtime.InteropServices.COMException) { return false; }
                }
            }
        };
    }

    public void Dispose() { lock (sync) Stop(); }
}
