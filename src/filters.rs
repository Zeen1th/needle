//! The launcher menu and query parser use the same shortcuts. The six file
//! groups follow the Everything 1.4 PowerToys Run filter conventions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Folders,
    Files,
    Group(&'static str),
    Extension,
}

pub struct Filter {
    pub token: &'static str,
    pub label: &'static str,
    pub kind: Kind,
}
pub static FILTERS: &[Filter] = &[
    Filter {
        token: "!",
        label: "Folders",
        kind: Kind::Folders,
    },
    Filter {
        token: "file:",
        label: "Files",
        kind: Kind::Files,
    },
    Filter {
        token: "audio:",
        label: "Audio",
        kind: Kind::Group(
            "aac;ac3;aif;aifc;aiff;amr;ape;au;cda;dts;fla;flac;it;m1a;m2a;m3u;m4a;m4b;m4p;mid;midi;mka;mod;mp2;mp3;mpa;ogg;opus;ra;rmi;snd;spc;umx;voc;wav;weba;wma;xm",
        ),
    },
    Filter {
        token: "zip:",
        label: "Archives",
        kind: Kind::Group(
            "7z;ace;arj;bz2;cab;gz;gzip;jar;r00;r01;r02;r03;r04;r05;r06;r07;r08;r09;r10;r11;r12;r13;r14;r15;r16;r17;r18;r19;r20;r21;r22;r23;r24;r25;r26;r27;r28;r29;rar;tar;tgz;z;zip",
        ),
    },
    Filter {
        token: "doc:",
        label: "Documents",
        kind: Kind::Group(
            "c;cc;chm;cpp;cs;css;csv;cxx;doc;docm;docx;dot;dotm;dotx;epub;gh;h;hpp;htm;html;hxx;ini;java;js;json;lua;mht;mhtml;mobi;odp;ods;odt;pdf;php;potm;potx;ppam;pps;ppsm;ppsx;ppt;pptm;pptx;pub;py;rtf;sldm;sldx;thmx;txt;vb;vsd;wpd;wps;wri;xlam;xls;xlsb;xlsm;xlsx;xltm;xltx;xml",
        ),
    },
    Filter {
        token: "exe:",
        label: "Executables",
        kind: Kind::Group("bat;cmd;exe;msi;msp;msu;ps1;scr"),
    },
    Filter {
        token: "pic:",
        label: "Pictures",
        kind: Kind::Group(
            "ani;apng;bmp;bpg;cur;gif;ico;jfi;jfif;jif;jpe;jpeg;jpg;pcx;png;psb;psd;rle;svg;tga;tif;tiff;webp;wmf",
        ),
    },
    Filter {
        token: "video:",
        label: "Videos",
        kind: Kind::Group(
            "3g2;3gp;3gp2;3gpp;amv;asf;asx;avi;bdmv;bik;d2v;divx;drc;dsa;dsm;dss;dsv;evo;f4v;flc;fli;flic;flv;hdmov;ifo;ivf;m1v;m2p;m2t;m2ts;m2v;m4v;mkv;mov;mp2v;mp4;mp4v;mpe;mpeg;mpg;mpls;mpv2;mpv4;mts;ogm;ogv;pss;pva;qt;ram;ratdvd;rm;rmm;rmvb;roq;rpm;smil;smk;swf;tp;tpr;ts;vob;vp6;webm;wm;wmp;wmv",
        ),
    },
    Filter {
        token: "ext:",
        label: "By extension",
        kind: Kind::Extension,
    },
];

/// Recognize a prefix without folding the text that will be returned to the edit box.
pub fn split(text: &str) -> Option<(&'static Filter, &str)> {
    let text = text.trim_start();
    let strip = |prefix: &str| {
        text.get(..prefix.len())
            .filter(|s| s.eq_ignore_ascii_case(prefix))
            .map(|_| &text[prefix.len()..])
    };
    if let Some(rest) = strip("folder:") {
        return Some((&FILTERS[0], rest));
    }
    if let Some(rest) = strip("*.") {
        return Some((FILTERS.last()?, rest));
    }
    FILTERS
        .iter()
        .find_map(|f| strip(f.token).map(|rest| (f, rest)))
}

/// Strip a single leading filter, including its extension list if present.
pub fn name_part(raw: &str) -> &str {
    let Some((filter, rest)) = split(raw) else {
        return raw.trim_start();
    };
    if filter.kind == Kind::Extension {
        rest.split_once(char::is_whitespace)
            .map_or("", |(_, s)| s.trim_start())
    } else {
        rest.trim_start()
    }
}

/// Keep a user's search words when changing filters. The caret goes directly
/// after ext: so it is ready for a list such as jpg;png.
pub fn replace(raw: &str, choice: Option<&Filter>) -> (String, usize) {
    let name = name_part(raw);
    if let Some(f) = choice {
        if f.kind == Kind::Extension {
            let separator = if name.is_empty() { "" } else { " " };
            return (format!("{}{separator}{name}", f.token), f.token.len());
        }
        let query = format!("{} {name}", f.token);
        let caret = query.encode_utf16().count();
        (query, caret)
    } else {
        (name.to_owned(), name.encode_utf16().count())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn changing_filter_keeps_name_and_utf16_caret() {
        let pic = FILTERS.iter().find(|f| f.token == "pic:").unwrap();
        assert_eq!(replace("! 🦀", Some(pic)), ("pic: 🦀".into(), 7));
        assert_eq!(
            replace("folder:photos", FILTERS.last()),
            ("ext: photos".into(), 4)
        );
        assert_eq!(
            replace("ext:png;jpg summer 2025", None),
            ("summer 2025".into(), 11)
        );
        assert_eq!(name_part("!Sample"), "Sample");
        assert_eq!(name_part("Doc:report"), "report");
        assert_eq!(name_part("*.pdf draft"), "draft");
        assert_eq!(name_part(r"C:\!Sample"), r"C:\!Sample");
    }
}
