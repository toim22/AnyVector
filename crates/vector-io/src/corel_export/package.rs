//! The ZIP file around the stream of a CorelDRAW X5 drawing: the small XML files CorelDRAW writes next to
//! it, and its preview pictures.

use super::container::{MIMETYPE, STREAM};
use super::records::{paper, Guid};
use crate::cdr::xml_escape;
use crate::{IoError, Result};
use std::io::{Cursor, Write};
use vector_core::color::Color;
use vector_core::document::{ColorSettings, DocInfo, RenderingIntent, DEFAULT_CMYK_PROFILE, DEFAULT_GRAY_PROFILE, DEFAULT_RGB_PROFILE};

/// What the small files say of a drawing.
#[derive(Clone, Debug, Default)]
pub(crate) struct About {
    pub id: Guid,
    /// The size of the first page, in file units.
    pub width: i32,
    pub height: i32,
    pub pages: usize,
    pub dpi: u32,
    /// The names of the layers and of the objects.
    pub layers: Vec<String>,
    pub objects: Vec<String>,
    /// The colors the drawing uses, each once.
    pub colors: Vec<Color>,
    /// The box of what the first page shows: left, top, right, bottom.
    pub drawn: [i32; 4],
    /// How many of what the drawing has, by the names [`COUNTED`] has for them ("Objects/Rect").
    pub counts: std::collections::BTreeMap<String, usize>,
    /// The drawing's title, author and so on, and its main color model and profiles.
    pub info: DocInfo,
    pub settings: ColorSettings,
}

/// A picture of the drawing, 24 bits a pixel.
pub(crate) struct Preview {
    pub w: u32,
    pub h: u32,
    /// Row by row from the top; what is not drawn is white.
    pub rgba: Vec<u8>,
}

pub(crate) fn guid_text(g: &Guid) -> String {
    let h: Vec<String> = [3, 2, 1, 0, 5, 4, 7, 6, 8, 9, 10, 11, 12, 13, 14, 15].iter().map(|i| format!("{:02x}", g[*i])).collect();
    format!("{}-{}-{}-{}-{}", h[..4].concat(), h[4..6].concat(), h[6..8].concat(), h[8..10].concat(), h[10..].concat())
}

/// `color/color.xml`: the drawing's main color model, its profiles if they aren't the usual ones, and what its
/// colors are in.
fn color_xml(a: &About) -> String {
    let cmyk = a.colors.iter().any(|c| c.cmyk.is_some());
    let rgb = a.colors.iter().any(|c| c.cmyk.is_none());
    let s = &a.settings;
    let model = if s.cmyk { "Cmyk" } else { "Rgb" };
    let intent = match s.intent {
        RenderingIntent::Perceptual => "Perceptual",
        RenderingIntent::RelativeColorimetric => "RelativeColorimetric",
        RenderingIntent::Saturation => "Saturation",
        RenderingIntent::AbsoluteColorimetric => "AbsoluteColorimetric",
    };
    // (CorelDRAW leaves out the model and the intent when it doesn't know the last one: every computer has sRGB)
    let own = [("Grayscale", &s.gray_profile, DEFAULT_GRAY_PROFILE), ("Cmyk", &s.cmyk_profile, DEFAULT_CMYK_PROFILE), ("Rgb", &s.rgb_profile, DEFAULT_RGB_PROFILE)];
    let profiles: String = if own.iter().any(|(_, name, usual)| name != usual) {
        own.iter().map(|(id, name, _)| format!("<ColorProfile id=\"{id}\">{}</ColorProfile>", xml_escape(name))).collect()
    } else {
        String::new()
    };
    format!("<Color><ColorContext>{profiles}<ColorModel>{model}</ColorModel><RenderingIntent>{intent}</RenderingIntent></ColorContext><HasRgbObjects>{rgb}</HasRgbObjects><HasCmykObjects>{cmyk}</HasCmykObjects><HasGrayscaleObjects>false</HasGrayscaleObjects></Color>\r\n")
}

/// `color/docPalette.xml`: the drawing's own palette.
fn palette_xml(a: &About, guid: &Guid) -> String {
    let entry = |c: &Color| {
        let (model, names, inks, whole) = match c.cmyk {
            Some(i) => ("CMYK", "CMYK", i.map(|v| v.min(100)).to_vec(), 100.0),
            None => ("RGB", "RGB", vec![c.r, c.g, c.b], 255.0),
        };
        let name: Vec<String> = names.chars().zip(&inks).map(|(n, v)| format!("{n}{v}")).collect();
        let tints: Vec<String> = inks.iter().map(|v| significant(*v as f64 / whole, 6)).collect();
        format!("<color cs=\"{model}\" name=\"{}\" tints=\"{}\"/>", name.join(" "), tints.join(","))
    };
    let head = format!("<?xml version=\"1.0\"?>\r\n<palette guid=\"{}\" name=\"Document Palette\"", guid_text(guid));
    if a.colors.is_empty() {
        return head + "/>\r\n";
    }
    format!("{head}><colors><page>{}</page></colors></palette>\r\n", a.colors.iter().map(entry).collect::<String>())
}

const XMP: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" ?>\n<x:xmpmeta xmlns:x=\"adobe:ns:meta/\">\n    <rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n        <rdf:Description rdf:about=\"\" xmlns=\"http://namespace.corel.com/Cdr/metadata\"";
const XMP_END: &str = "        </rdf:Description>\n    </rdf:RDF>\n</x:xmpmeta>\n";

/// An element `depth` steps in, with a text.
fn element(depth: usize, tag: &str, text: &str) -> String {
    let i = "    ".repeat(depth);
    if text.is_empty() {
        format!("{i}<{tag} />\n")
    } else {
        format!("{i}<{tag}>{}</{tag}>\n", xml_escape(text))
    }
}

/// An element with a list of texts.
fn bag(depth: usize, tag: &str, items: &[String]) -> String {
    let i = "    ".repeat(depth);
    let list = if items.is_empty() {
        element(depth + 1, "rdf:Bag", "")
    } else {
        let items: String = items.iter().map(|s| element(depth + 2, "rdf:li", s)).collect();
        format!("{i}    <rdf:Bag>\n{items}{i}    </rdf:Bag>\n")
    };
    format!("{i}<{tag}>\n{list}{i}</{tag}>\n")
}

fn names(list: &[String]) -> Vec<String> {
    let mut v: Vec<String> = list.iter().filter(|s| !s.is_empty()).cloned().collect();
    v.sort();
    v.dedup();
    v
}

/// `metadata/textinfo.xml`: the names in the drawing, for a search.
fn textinfo_xml(a: &About) -> String {
    format!("{XMP}>\n{}{}{}{XMP_END}", bag(3, "ObjectNames", &names(&a.objects)), bag(3, "LayerNames", &names(&a.layers)), bag(3, "PageNames", &[]))
}

/// A number with so many digits, without zeros at the end.
fn significant(v: f64, digits: i32) -> String {
    if v == 0.0 {
        return "0".into();
    }
    let after = (digits - 1 - v.abs().log10().floor() as i32).max(0) as usize;
    let s = format!("{v:.after$}");
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s }
}

/// What `metadata/metadata.xml` counts, in its order.
const COUNTED: [(&str, &str); 4] = [
    ("Effects", "Perspective Envelope DropShadow Blend Extrude Bevel Contour PowerClip Clone Lens Transparency Distortion"),
    ("Objects", "Total Group Curve Rect Bitmap Ellipse MeshFill Polygon OLE/Linked OLE/Embedded Guideline Symbol/Definitions Symbol/Instances Text"),
    ("CurveInfo", "Subpaths Nodes MaxNodes"),
    ("TextInfo", "ParagraphText ArtisticText Frames EmptyFrames Paragraphs Lines Words Characters"),
];

/// `metadata/metadata.xml`: the drawing's properties.
fn metadata_xml(a: &About) -> String {
    let inches = |v: i32| significant(v as f64 / 254_000.0, 15);
    let (name, size) = match paper(a.width, a.height) {
        3 => ("Letter", None),
        15 => ("A4", Some(format!("{} x {} mm", significant(a.width as f64 / 1e4, 15), significant(a.height as f64 / 1e4, 15)))),
        _ => ("", None),
    };
    let size = size.unwrap_or_else(|| format!("{} x {} in", inches(a.width), inches(a.height)));
    let count = |k: &str| a.counts.get(k).copied().unwrap_or(0).to_string();
    let text = |tag: &str, v: &str| element(3, tag, v);
    let list = |tag: &str| bag(3, tag, &[]);
    let inside = |tag: &str, body: String| format!("            <{tag}>\n{body}            </{tag}>\n");
    let counted = |section: &str| -> String {
        let names = COUNTED.iter().find(|c| c.0 == section).map(|c| c.1).unwrap_or_default();
        let mut s = String::new();
        let mut open = "";
        for name in names.split(' ') {
            let (group, leaf) = name.split_once('/').unwrap_or(("", name));
            if group != open {
                if !open.is_empty() {
                    s += &format!("                </{open}>\n");
                }
                if !group.is_empty() {
                    s += &format!("                <{group}>\n");
                }
                open = group;
            }
            s += &element(if group.is_empty() { 4 } else { 5 }, leaf, &count(&format!("{section}/{name}")));
        }
        s
    };
    // the kinds of fills and of outlines, and what their colors are in
    let painted = |section: &str, names: &str| -> String {
        let kinds: String = names.split(' ').map(|n| element(4, n, &count(&format!("{section}/{n}")))).collect();
        let models: Vec<String> = ["CMYK", "RGB"].iter().filter(|m| a.counts.contains_key(&format!("{section}/{m}"))).map(|m| m.to_string()).collect();
        kinds + &bag(4, "Colors", &models) + &bag(4, "Palettes", &[]) + &bag(4, "SpotColors", &[])
    };
    let profile = |tag: &str, name: &str| format!("                    <{tag}>\n{}                    </{tag}>\n", element(6, "Name", name));
    let [l, t, r, b] = a.drawn;
    let landscape = if a.width >= a.height { "2" } else { "1" };
    let (pages, dpi) = (a.pages.to_string(), a.dpi.to_string());

    let mut s = format!("{XMP} xmlns:crl=\"http://namespace.corel.com/zcf/metadata/1.0/\">\n");
    s += &list("FontsUsed");
    s += &text("CoreVersion", "1500");
    let i = &a.info;
    s += &(text("Keywords", &i.keywords) + &text("Notes", &i.notes));
    if !i.title.is_empty() {
        s += &text("Title", &i.title);
    }
    s += &(text("Author", &i.author) + &text("Subject", &i.subject) + &text("Copyright", &i.copyright));
    s += &text("Revision", "0");
    ["LastAuthor", "Sided", "Folds", "Type", "Industry"].iter().for_each(|t| s += &text(t, ""));
    s += &(text("ProductId", "0") + &text("ProductName", "AnyVector") + &text("AppVersion", "1500") + &text("BuildNumber", "0") + &text("Platform", "0") + &text("Locale", "1033"));
    ["RiffCompressionRatio", "EmbeddedOleObjects", "FontsEmbedded"].iter().for_each(|t| s += &text(t, "0"));
    s += &(text("Language", "1033") + &text("DocID", &guid_text(&a.id)) + &text("NumPages", &pages) + &text("NumLayers", &a.layers.len().to_string()));
    s += &(text("PageWidth", &a.width.to_string()) + &text("PageHeight", &a.height.to_string()) + &text("PageDimensions", &size) + &text("PageSizeName", name));
    s += &(text("PageOrientation", landscape) + &text("ResolutionX", &dpi) + &text("ResolutionY", &dpi));
    s += &(inside("Effects", counted("Effects")) + &inside("Objects", counted("Objects")) + &inside("CurveInfo", counted("CurveInfo")));
    s += &inside("BitmapInfo", bag(4, "Types", &[]) + &bag(4, "LinkPaths", &[]));
    s += &inside("TextInfo", counted("TextInfo") + &element(4, "DocFormatterId", "1500") + &bag(4, "Languages", &[]));
    s += &list("Styles");
    s += &inside("Fills", painted("Fills", "None Uniform Fountain Texture Postscript Hatch Pattern"));
    s += &inside("Outlines", painted("Outlines", "None Solid Dashed Enhanced BehindFill ScalePen Hairline"));
    s += &format!("            <ClipRect bottom=\"{b}\" left=\"{l}\" right=\"{r}\" top=\"{t}\" />\n");
    let c = &a.settings;
    let profiles = profile("Rgb", &c.rgb_profile) + &profile("Cmyk", &c.cmyk_profile) + &profile("Grayscale", &c.gray_profile);
    s += &inside("Color", format!("                <Profiles>\n{profiles}                </Profiles>\n"));
    let intent = RenderingIntent::ALL.iter().position(|x| *x == c.intent).unwrap_or(1).to_string();
    s += &(text("colorMode", if c.cmyk { "1" } else { "0" }) + &text("renderingIntent", &intent) + &text("Properties", ""));
    s += &inside("crl:Category", element(4, "rdf:Alt", ""));
    s + XMP_END
}

/// `links.xml`: no linked files.
const LINKS: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" ?>\n<linkInfo />\n";

/// A BMP file of a preview, on white.
fn bmp(p: &Preview) -> Vec<u8> {
    let stride = (p.w as usize * 3).div_ceil(4) * 4;
    let size = stride * p.h as usize;
    let mut out = b"BM".to_vec();
    out.extend((54 + size as u32).to_le_bytes());
    out.extend([0; 4]);
    for v in [54, 40, p.w, p.h] {
        out.extend(v.to_le_bytes());
    }
    out.extend([1, 0, 24, 0]);
    for v in [0, size as u32, 3780, 3780, 0, 0] {
        out.extend(v.to_le_bytes());
    }
    for row in p.rgba.chunks_exact(p.w as usize * 4).rev() {
        let end = out.len() + stride;
        for px in row.chunks_exact(4) {
            let on_white = |v: u8| ((v as u32 * px[3] as u32 + 255 * (255 - px[3] as u32) + 127) / 255) as u8;
            out.extend([on_white(px[2]), on_white(px[1]), on_white(px[0])]);
        }
        out.resize(end, 0);
    }
    out
}

/// A file in a drawing.
pub(crate) struct File {
    pub name: String,
    pub data: Vec<u8>,
    /// It is not compressed.
    pub stored: bool,
}

/// The files of a CorelDRAW drawing, in the order CorelDRAW writes them.
pub(crate) fn files(stream: Vec<u8>, a: &About, palette: &Guid, previews: &[Preview]) -> Vec<File> {
    let stored = |name: &str, data: Vec<u8>| File { name: name.into(), data, stored: true };
    let deflated = |name: &str, data: Vec<u8>| File { name: name.into(), data, stored: false };
    let mut v = vec![stored("mimetype", MIMETYPE.into()), stored(STREAM, stream)];
    for (i, p) in previews.iter().enumerate() {
        let name = if i == 0 { "thumbnail".to_string() } else { format!("page{i}") };
        v.push(deflated(&format!("metadata/thumbnails/{name}.bmp"), bmp(p)));
    }
    v.push(deflated("color/color.xml", color_xml(a).into()));
    v.push(deflated("metadata/textinfo.xml", textinfo_xml(a).into()));
    v.push(deflated("color/docPalette.xml", palette_xml(a, palette).into()));
    v.push(deflated("metadata/metadata.xml", metadata_xml(a).into()));
    v.push(deflated("links.xml", LINKS.into()));
    v
}

/// The ZIP file with those files.
pub(crate) fn zip_file(files: &[File]) -> Result<Vec<u8>> {
    let failed = |e: zip::result::ZipError| IoError::Format(e.to_string());
    let mut z = zip::ZipWriter::new(Cursor::new(vec![]));
    for f in files {
        let how = if f.stored { zip::CompressionMethod::Stored } else { zip::CompressionMethod::Deflated };
        let options = zip::write::SimpleFileOptions::default().compression_method(how);
        z.start_file(f.name.as_str(), options).map_err(failed)?;
        z.write_all(&f.data)?;
    }
    Ok(z.finish().map_err(failed)?.into_inner())
}
