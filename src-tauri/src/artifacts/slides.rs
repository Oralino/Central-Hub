//! Slides artifact (T-069): reads a .pptx into a simple layout the UI can draw: each slide's
//! background, its text boxes (paragraphs, levels, runs with size, weight and colour), its
//! pictures, tables and speaker notes, with positions in EMU on the slide.
//!
//! This is not a full PowerPoint renderer: themes are resolved for colours only, placeholder
//! positions are taken from the slide's layout and master, and charts and SmartArt show as
//! labelled boxes. Pictures are not inlined: the UI asks for each one with
//! `artifact_pptx_media`, which only serves files from the deck's `ppt/media/` folder.

use std::collections::HashMap;
use std::io::{Read, Seek};

use quick_xml::events::Event;
use quick_xml::{Reader, XmlVersion};
use serde::Serialize;

use super::{resolve_in_root, resolve_root};

/// Largest deck read, and largest single part (XML or picture) inside it.
const MAX_DECK: u64 = 200 * 1024 * 1024;
const MAX_PART: u64 = 32 * 1024 * 1024;
const MAX_SLIDES: usize = 500;
/// Most XML read from one deck in total, so many parts at `MAX_PART` can't add up.
const MAX_DECK_XML: u64 = 128 * 1024 * 1024;
/// Deepest element nesting parsed. `Node::find`, the shape walk and `Node`'s drop are
/// recursive, so a deeper document would overflow the stack; real slides nest a few
/// dozen levels at most.
pub const MAX_DEPTH: usize = 100;
/// Most elements parsed from one part: each costs far more memory than its bytes.
pub const MAX_NODES: usize = 400_000;

// ---------------------------------------------------------------------------------------
// A tiny DOM over quick-xml: enough to walk DrawingML by local names.

#[derive(Debug, Default, Clone)]
pub struct Node {
    /// Local name ("sp", "t"), without the namespace prefix.
    pub name: String,
    pub attrs: Vec<(String, String)>,
    pub children: Vec<Node>,
    pub text: String,
}

impl Node {
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }
    pub fn child(&self, name: &str) -> Option<&Node> {
        self.children.iter().find(|c| c.name == name)
    }
    pub fn kids<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Node> + 'a {
        self.children.iter().filter(move |c| c.name == name)
    }
    /// Follows a path of child names.
    pub fn at(&self, path: &[&str]) -> Option<&Node> {
        path.iter().try_fold(self, |n, p| n.child(p))
    }
    /// First descendant with this name, depth first.
    pub fn find(&self, name: &str) -> Option<&Node> {
        for c in &self.children {
            if c.name == name {
                return Some(c);
            }
            if let Some(n) = c.find(name) {
                return Some(n);
            }
        }
        None
    }
    fn int(&self, name: &str) -> Option<i64> {
        self.attr(name).and_then(|v| v.parse().ok())
    }
}

fn local(name: &str) -> String {
    match name.rfind(':') {
        Some(i) => name[i + 1..].to_string(),
        None => name.to_string(),
    }
}

fn element(e: &quick_xml::events::BytesStart<'_>) -> Node {
    let attrs = e
        .attributes()
        .flatten()
        .map(|a| {
            let k = a.key.as_ref().to_string();
            let v = a
                .normalized_value(XmlVersion::Implicit1_0)
                .map(|v| v.into_owned())
                .unwrap_or_default();
            (k, v)
        })
        .collect();
    Node {
        name: local(e.name().as_ref()),
        attrs,
        ..Default::default()
    }
}

pub fn parse_xml(xml: &str) -> Result<Node, String> {
    let mut reader = Reader::from_str(xml);
    let mut stack: Vec<Node> = vec![Node::default()];
    let mut nodes = 0usize;
    let mut count = || {
        nodes += 1;
        if nodes > MAX_NODES {
            Err("The slide XML has too many elements to show.".to_string())
        } else {
            Ok(())
        }
    };
    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                count()?;
                if stack.len() > MAX_DEPTH {
                    return Err("The slide XML is nested too deeply to show.".into());
                }
                stack.push(element(&e));
            }
            Ok(Event::Empty(e)) => {
                count()?;
                let n = element(&e);
                if let Some(top) = stack.last_mut() {
                    top.children.push(n);
                }
            }
            Ok(Event::End(_)) => {
                if stack.len() > 1 {
                    let n = stack.pop().unwrap_or_default();
                    if let Some(top) = stack.last_mut() {
                        top.children.push(n);
                    }
                }
            }
            Ok(Event::Text(t)) => {
                if let Some(top) = stack.last_mut() {
                    top.text.push_str(&t.xml10_content());
                }
            }
            Ok(Event::CData(t)) => {
                if let Some(top) = stack.last_mut() {
                    top.text.push_str(&t);
                }
            }
            Ok(Event::GeneralRef(r)) => {
                if let Some(top) = stack.last_mut() {
                    let ch = r.resolve_char_ref().ok().flatten().or(match &*r {
                        "lt" => Some('<'),
                        "gt" => Some('>'),
                        "amp" => Some('&'),
                        "quot" => Some('"'),
                        "apos" => Some('\''),
                        _ => None,
                    });
                    if let Some(c) = ch {
                        top.text.push(c);
                    }
                }
            }
            Ok(Event::Eof) => break,
            Ok(_) => {}
            Err(e) => return Err(format!("The slide XML couldn't be read: {e}")),
        }
    }
    while stack.len() > 1 {
        let n = stack.pop().unwrap_or_default();
        if let Some(top) = stack.last_mut() {
            top.children.push(n);
        }
    }
    Ok(stack.pop().unwrap_or_default())
}

// ---------------------------------------------------------------------------------------
// Output

#[derive(Debug, Serialize, Clone, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Run {
    pub text: String,
    /// Points.
    pub size: Option<f32>,
    pub bold: bool,
    pub italic: bool,
    /// `#rrggbb`.
    pub color: Option<String>,
}

#[derive(Debug, Serialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct Paragraph {
    pub level: u32,
    /// "l", "ctr", "r", "just".
    pub align: Option<String>,
    pub bullet: bool,
    pub runs: Vec<Run>,
}

#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum Shape {
    Text {
        #[serde(flatten)]
        frame: Frame,
        fill: Option<String>,
        /// "title", "body", "subTitle" … for placeholders.
        placeholder: Option<String>,
        paragraphs: Vec<Paragraph>,
        /// "t", "ctr", "b".
        anchor: Option<String>,
    },
    Picture {
        #[serde(flatten)]
        frame: Frame,
        /// Path inside the deck, `ppt/media/image3.png`.
        media: String,
    },
    Table {
        #[serde(flatten)]
        frame: Frame,
        rows: Vec<Vec<String>>,
    },
    /// Charts, SmartArt and other content shown as a labelled box.
    Other {
        #[serde(flatten)]
        frame: Frame,
        label: String,
    },
}

#[derive(Debug, Serialize, Clone, Copy, Default, PartialEq)]
pub struct Frame {
    pub x: i64,
    pub y: i64,
    pub w: i64,
    pub h: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Slide {
    pub index: usize,
    pub title: String,
    pub background: Option<String>,
    pub shapes: Vec<Shape>,
    pub notes: String,
    pub hidden: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Deck {
    /// EMU (914,400 per inch).
    pub width: i64,
    pub height: i64,
    pub slides: Vec<Slide>,
    /// Default text colour from the theme (`tx1`).
    pub text_color: String,
    pub size: u64,
}

// ---------------------------------------------------------------------------------------
// Reading

struct Pkg<R: Read + Seek> {
    zip: zip::ZipArchive<R>,
    /// XML bytes read so far, against `MAX_DECK_XML`.
    read: u64,
}

impl<R: Read + Seek> Pkg<R> {
    fn text(&mut self, name: &str) -> Option<String> {
        let f = self.zip.by_name(name).ok()?;
        // The size in the zip header can lie, so the read itself is capped too.
        let left = MAX_PART.min(MAX_DECK_XML.saturating_sub(self.read));
        if f.size() > left {
            return None;
        }
        let mut buf = Vec::new();
        f.take(left + 1).read_to_end(&mut buf).ok()?;
        if buf.len() as u64 > left {
            return None;
        }
        self.read += buf.len() as u64;
        String::from_utf8(buf).ok()
    }
    fn xml(&mut self, name: &str) -> Option<Node> {
        parse_xml(&self.text(name)?).ok()
    }
    /// Relationship id → target part, resolved against the part's folder.
    fn rels(&mut self, part: &str) -> HashMap<String, String> {
        let (dir, file) = part.rsplit_once('/').unwrap_or(("", part));
        let rels = format!("{dir}/_rels/{file}.rels");
        let mut out = HashMap::new();
        let doc = self.xml(&rels).unwrap_or_default();
        for r in doc
            .child("Relationships")
            .into_iter()
            .flat_map(|root| root.kids("Relationship"))
        {
            if r.attr("TargetMode") == Some("External") {
                continue;
            }
            if let (Some(id), Some(t)) = (r.attr("Id"), r.attr("Target")) {
                out.insert(id.to_string(), join_part(dir, t));
            }
        }
        out
    }
}

/// `ppt/slides` + `../media/image1.png` → `ppt/media/image1.png`.
pub fn join_part(dir: &str, target: &str) -> String {
    let mut parts: Vec<&str> = if target.starts_with('/') {
        Vec::new()
    } else {
        dir.split('/').filter(|p| !p.is_empty()).collect()
    };
    for p in target.trim_start_matches('/').split('/') {
        match p {
            ".." => {
                parts.pop();
            }
            "." | "" => {}
            p => parts.push(p),
        }
    }
    parts.join("/")
}

type Theme = HashMap<String, String>;

fn theme_colors(doc: &Node) -> Theme {
    let mut out = HashMap::new();
    if let Some(scheme) = doc.find("clrScheme") {
        for c in &scheme.children {
            let hex = c
                .child("srgbClr")
                .and_then(|n| n.attr("val"))
                .or_else(|| c.child("sysClr").and_then(|n| n.attr("lastClr")));
            if let Some(h) = hex {
                out.insert(c.name.clone(), format!("#{}", h.to_lowercase()));
            }
        }
    }
    for (alias, real) in [
        ("tx1", "dk1"),
        ("bg1", "lt1"),
        ("tx2", "dk2"),
        ("bg2", "lt2"),
    ] {
        if let Some(v) = out.get(real).cloned() {
            out.insert(alias.to_string(), v);
        }
    }
    out
}

/// A `solidFill`-like node's colour (srgbClr or schemeClr through the theme).
fn color_of(fill: &Node, theme: &Theme) -> Option<String> {
    if let Some(c) = fill.child("srgbClr").and_then(|n| n.attr("val")) {
        return Some(format!("#{}", c.to_lowercase()));
    }
    if let Some(c) = fill.child("schemeClr").and_then(|n| n.attr("val")) {
        return theme.get(c).cloned();
    }
    None
}

fn frame_of(xfrm: &Node) -> Option<Frame> {
    let off = xfrm.child("off")?;
    let ext = xfrm.child("ext")?;
    Some(Frame {
        x: off.int("x")?,
        y: off.int("y")?,
        w: ext.int("cx")?,
        h: ext.int("cy")?,
    })
}

/// Maps a frame inside a group to slide coordinates.
#[derive(Clone, Copy)]
struct Xform {
    sx: f64,
    sy: f64,
    dx: f64,
    dy: f64,
}

impl Xform {
    const ID: Xform = Xform {
        sx: 1.0,
        sy: 1.0,
        dx: 0.0,
        dy: 0.0,
    };
    fn apply(&self, f: Frame) -> Frame {
        Frame {
            x: (f.x as f64 * self.sx + self.dx) as i64,
            y: (f.y as f64 * self.sy + self.dy) as i64,
            w: (f.w as f64 * self.sx) as i64,
            h: (f.h as f64 * self.sy) as i64,
        }
    }
    fn group(&self, xfrm: &Node) -> Xform {
        let (Some(f), Some(ch_off), Some(ch_ext)) =
            (frame_of(xfrm), xfrm.child("chOff"), xfrm.child("chExt"))
        else {
            return *self;
        };
        let cx = ch_off.int("x").unwrap_or(0) as f64;
        let cy = ch_off.int("y").unwrap_or(0) as f64;
        let cw = ch_ext.int("cx").unwrap_or(1).max(1) as f64;
        let chh = ch_ext.int("cy").unwrap_or(1).max(1) as f64;
        let sx = f.w as f64 / cw;
        let sy = f.h as f64 / chh;
        let inner = Xform {
            sx,
            sy,
            dx: f.x as f64 - cx * sx,
            dy: f.y as f64 - cy * sy,
        };
        Xform {
            sx: self.sx * inner.sx,
            sy: self.sy * inner.sy,
            dx: self.sx * inner.dx + self.dx,
            dy: self.sy * inner.dy + self.dy,
        }
    }
}

/// Placeholder key: (type, idx). Slides refer to layout placeholders by idx, else by type.
fn ph_of(sp: &Node) -> Option<(String, Option<String>)> {
    let ph = sp.find("nvPr").and_then(|n| n.child("ph"))?;
    Some((
        ph.attr("type").unwrap_or("body").to_string(),
        ph.attr("idx").map(str::to_string),
    ))
}

/// Placeholder frames of a layout or master: by idx and by type.
fn placeholder_frames(doc: &Node) -> (HashMap<String, Frame>, HashMap<String, Frame>) {
    let mut by_idx = HashMap::new();
    let mut by_type = HashMap::new();
    if let Some(tree) = doc.find("spTree") {
        for sp in tree.kids("sp") {
            let (Some((ty, idx)), Some(f)) =
                (ph_of(sp), sp.at(&["spPr", "xfrm"]).and_then(frame_of))
            else {
                continue;
            };
            if let Some(i) = idx {
                by_idx.insert(i, f);
            }
            by_type.entry(ty).or_insert(f);
        }
    }
    (by_idx, by_type)
}

struct Inherit {
    layout: (HashMap<String, Frame>, HashMap<String, Frame>),
    master: (HashMap<String, Frame>, HashMap<String, Frame>),
}

impl Inherit {
    fn frame(&self, ty: &str, idx: Option<&str>) -> Option<Frame> {
        let alias = match ty {
            "ctrTitle" => "title",
            "subTitle" => "body",
            t => t,
        };
        for (by_idx, by_type) in [&self.layout, &self.master] {
            if let Some(f) = idx.and_then(|i| by_idx.get(i)) {
                return Some(*f);
            }
            if let Some(f) = by_type.get(ty).or_else(|| by_type.get(alias)) {
                return Some(*f);
            }
        }
        None
    }
}

fn paragraphs(body: &Node, theme: &Theme) -> Vec<Paragraph> {
    body.kids("p")
        .map(|p| {
            let ppr = p.child("pPr");
            let mut runs = Vec::new();
            for r in &p.children {
                let text = match r.name.as_str() {
                    "r" | "fld" => r.child("t").map(|t| t.text.clone()).unwrap_or_default(),
                    "br" => "\n".to_string(),
                    _ => continue,
                };
                let rpr = r.child("rPr");
                runs.push(Run {
                    text,
                    size: rpr.and_then(|n| n.int("sz")).map(|s| s as f32 / 100.0),
                    bold: rpr.and_then(|n| n.attr("b")) == Some("1"),
                    italic: rpr.and_then(|n| n.attr("i")) == Some("1"),
                    color: rpr
                        .and_then(|n| n.child("solidFill"))
                        .and_then(|f| color_of(f, theme)),
                });
            }
            Paragraph {
                level: ppr.and_then(|n| n.int("lvl")).unwrap_or(0).max(0) as u32,
                align: ppr.and_then(|n| n.attr("algn")).map(str::to_string),
                bullet: ppr
                    .is_some_and(|n| n.child("buChar").is_some() || n.child("buAutoNum").is_some()),
                runs,
            }
        })
        .collect()
}

fn shapes(
    tree: &Node,
    xf: Xform,
    theme: &Theme,
    rels: &HashMap<String, String>,
    inherit: &Inherit,
    out: &mut Vec<Shape>,
) {
    for n in &tree.children {
        match n.name.as_str() {
            "sp" => {
                let ph = ph_of(n);
                let own = n.at(&["spPr", "xfrm"]).and_then(frame_of);
                let frame = own.or_else(|| {
                    ph.as_ref()
                        .and_then(|(ty, idx)| inherit.frame(ty, idx.as_deref()))
                });
                let Some(frame) = frame else { continue };
                let paras = n
                    .child("txBody")
                    .map(|b| paragraphs(b, theme))
                    .unwrap_or_default();
                let fill = n
                    .at(&["spPr", "solidFill"])
                    .and_then(|f| color_of(f, theme));
                if fill.is_none()
                    && paras
                        .iter()
                        .all(|p| p.runs.iter().all(|r| r.text.trim().is_empty()))
                {
                    continue;
                }
                out.push(Shape::Text {
                    frame: xf.apply(frame),
                    fill,
                    placeholder: ph.map(|(t, _)| t),
                    anchor: n
                        .at(&["txBody", "bodyPr"])
                        .and_then(|b| b.attr("anchor"))
                        .map(str::to_string),
                    paragraphs: paras,
                });
            }
            "pic" => {
                let Some(frame) = n.at(&["spPr", "xfrm"]).and_then(frame_of) else {
                    continue;
                };
                let embed = n
                    .find("blip")
                    .and_then(|b| b.attr("r:embed").or_else(|| b.attr("embed")));
                if let Some(media) = embed.and_then(|id| rels.get(id)) {
                    out.push(Shape::Picture {
                        frame: xf.apply(frame),
                        media: media.clone(),
                    });
                }
            }
            "grpSp" => {
                let inner = n
                    .at(&["grpSpPr", "xfrm"])
                    .map(|x| xf.group(x))
                    .unwrap_or(xf);
                shapes(n, inner, theme, rels, inherit, out);
            }
            "graphicFrame" => {
                let Some(frame) = n.child("xfrm").and_then(frame_of) else {
                    continue;
                };
                let frame = xf.apply(frame);
                if let Some(tbl) = n.find("tbl") {
                    let rows = tbl
                        .kids("tr")
                        .map(|tr| {
                            tr.kids("tc")
                                .map(|tc| {
                                    tc.child("txBody")
                                        .map(|b| {
                                            paragraphs(b, theme)
                                                .iter()
                                                .map(|p| {
                                                    p.runs
                                                        .iter()
                                                        .map(|r| r.text.as_str())
                                                        .collect::<String>()
                                                })
                                                .collect::<Vec<_>>()
                                                .join("\n")
                                        })
                                        .unwrap_or_default()
                                })
                                .collect()
                        })
                        .collect();
                    out.push(Shape::Table { frame, rows });
                } else {
                    let uri = n
                        .find("graphicData")
                        .and_then(|g| g.attr("uri"))
                        .unwrap_or("");
                    let label = if uri.contains("chart") {
                        "Chart"
                    } else if uri.contains("diagram") {
                        "SmartArt"
                    } else {
                        "Embedded content"
                    };
                    out.push(Shape::Other {
                        frame,
                        label: label.to_string(),
                    });
                }
            }
            _ => {}
        }
    }
}

fn plain_text(n: &Node) -> String {
    let mut out = Vec::new();
    for p in n.kids("p") {
        let line: String = p
            .children
            .iter()
            .filter_map(|r| r.child("t").map(|t| t.text.as_str()))
            .collect();
        out.push(line);
    }
    out.join("\n").trim().to_string()
}

fn background(doc: &Node, theme: &Theme) -> Option<String> {
    let bg = doc.find("bg")?;
    if let Some(fill) = bg.find("solidFill") {
        return color_of(fill, theme);
    }
    bg.child("bgRef").and_then(|r| color_of(r, theme))
}

pub fn read_deck<R: Read + Seek>(reader: R, size: u64) -> Result<Deck, String> {
    let zip = zip::ZipArchive::new(reader)
        .map_err(|_| "This isn't a PowerPoint (.pptx) file.".to_string())?;
    let mut pkg = Pkg { zip, read: 0 };
    let pres = pkg
        .xml("ppt/presentation.xml")
        .ok_or("This .pptx has no presentation part.")?;
    let sz = pres.find("sldSz");
    let width = sz.and_then(|n| n.int("cx")).unwrap_or(12_192_000);
    let height = sz.and_then(|n| n.int("cy")).unwrap_or(6_858_000);
    let pres_rels = pkg.rels("ppt/presentation.xml");
    let theme_part = pres_rels
        .values()
        .find(|t| t.contains("theme/"))
        .cloned()
        .unwrap_or_else(|| "ppt/theme/theme1.xml".into());
    let theme = pkg
        .xml(&theme_part)
        .map(|d| theme_colors(&d))
        .unwrap_or_default();
    let order: Vec<String> = pres
        .find("sldIdLst")
        .map(|l| {
            l.kids("sldId")
                .filter_map(|s| s.attr("r:id").and_then(|id| pres_rels.get(id)).cloned())
                .collect()
        })
        .unwrap_or_default();

    let mut layouts: HashMap<String, Inherit> = HashMap::new();
    let mut master_bg: HashMap<String, Option<String>> = HashMap::new();
    let mut slides = Vec::new();
    for part in order.into_iter().take(MAX_SLIDES) {
        let Some(doc) = pkg.xml(&part) else { continue };
        let rels = pkg.rels(&part);
        let layout_part = rels.values().find(|t| t.contains("slideLayouts/")).cloned();
        let mut bg = background(&doc, &theme);
        if let Some(lp) = &layout_part {
            if !layouts.contains_key(lp) {
                let ldoc = pkg.xml(lp).unwrap_or_default();
                let lrels = pkg.rels(lp);
                let master = lrels
                    .values()
                    .find(|t| t.contains("slideMasters/"))
                    .cloned();
                let mdoc = master.as_ref().and_then(|m| pkg.xml(m)).unwrap_or_default();
                if let Some(m) = &master {
                    master_bg
                        .entry(m.clone())
                        .or_insert_with(|| background(&mdoc, &theme));
                }
                let lbg = background(&ldoc, &theme).or_else(|| {
                    master
                        .as_ref()
                        .and_then(|m| master_bg.get(m).cloned().flatten())
                });
                master_bg.insert(lp.clone(), lbg);
                layouts.insert(
                    lp.clone(),
                    Inherit {
                        layout: placeholder_frames(&ldoc),
                        master: placeholder_frames(&mdoc),
                    },
                );
            }
            if bg.is_none() {
                bg = master_bg.get(lp).cloned().flatten();
            }
        }
        let empty = Inherit {
            layout: Default::default(),
            master: Default::default(),
        };
        let inherit = layout_part
            .as_ref()
            .and_then(|l| layouts.get(l))
            .unwrap_or(&empty);
        let mut out = Vec::new();
        if let Some(tree) = doc.find("spTree") {
            shapes(tree, Xform::ID, &theme, &rels, inherit, &mut out);
        }
        let title = out
            .iter()
            .find_map(|s| match s {
                Shape::Text {
                    placeholder: Some(p),
                    paragraphs,
                    ..
                } if p == "title" || p == "ctrTitle" => Some(
                    paragraphs
                        .iter()
                        .map(|p| p.runs.iter().map(|r| r.text.as_str()).collect::<String>())
                        .collect::<Vec<_>>()
                        .join(" "),
                ),
                _ => None,
            })
            .unwrap_or_default();
        let notes = rels
            .values()
            .find(|t| t.contains("notesSlides/"))
            .cloned()
            .and_then(|n| pkg.xml(&n))
            .and_then(|d| {
                d.find("spTree").map(|tree| {
                    tree.kids("sp")
                        .filter(|sp| ph_of(sp).is_some_and(|(t, _)| t == "body"))
                        .filter_map(|sp| sp.child("txBody").map(plain_text))
                        .collect::<Vec<_>>()
                        .join("\n")
                })
            })
            .unwrap_or_default();
        slides.push(Slide {
            // Counted after skipped parts, so numbering has no gaps.
            index: slides.len(),
            title: title.trim().to_string(),
            background: bg,
            shapes: out,
            notes,
            hidden: doc.child("sld").and_then(|s| s.attr("show")) == Some("0"),
        });
    }
    Ok(Deck {
        width,
        height,
        slides,
        text_color: theme
            .get("dk1")
            .cloned()
            .unwrap_or_else(|| "#000000".into()),
        size,
    })
}

pub fn read_media<R: Read + Seek>(reader: R, name: &str) -> Result<Vec<u8>, String> {
    if !name.starts_with("ppt/media/") || name.contains("..") {
        return Err("Only pictures inside the deck can be read.".into());
    }
    let mut zip = zip::ZipArchive::new(reader).map_err(|e| e.to_string())?;
    let f = zip
        .by_name(name)
        .map_err(|_| format!("{name} isn't in the deck."))?;
    let too_large = || "That picture is too large to show.".to_string();
    if f.size() > MAX_PART {
        return Err(too_large());
    }
    let mut buf = Vec::new();
    f.take(MAX_PART + 1)
        .read_to_end(&mut buf)
        .map_err(|e| e.to_string())?;
    if buf.len() as u64 > MAX_PART {
        return Err(too_large());
    }
    Ok(buf)
}

fn open_deck(root: &str, path: &str) -> Result<(std::fs::File, u64), String> {
    let root = resolve_root(root)?;
    let p = resolve_in_root(&root, path, true)?;
    let size = std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
    if size > MAX_DECK {
        return Err("This deck is too large to show here; open it in PowerPoint.".into());
    }
    let f = std::fs::File::open(&p).map_err(|e| format!("{path} can't be read: {e}"))?;
    Ok((f, size))
}

// ---------------------------------------------------------------------------------------
// Commands

#[tauri::command(async)]
pub fn artifact_read_deck(root: String, path: String) -> Result<Deck, String> {
    let (f, size) = open_deck(&root, &path)?;
    read_deck(std::io::BufReader::new(f), size)
}

/// One picture of a deck, as raw bytes (an ArrayBuffer in the UI).
#[tauri::command(async)]
pub fn artifact_pptx_media(
    root: String,
    path: String,
    name: String,
) -> Result<tauri::ipc::Response, String> {
    let (f, _) = open_deck(&root, &path)?;
    read_media(std::io::BufReader::new(f), &name).map(tauri::ipc::Response::new)
}

/// A binary file of the artifact's folder as raw bytes, for viewers that decode in the UI
/// (PDF, Word). Capped at 64 MB.
#[tauri::command(async)]
pub fn artifact_read_bytes(root: String, path: String) -> Result<tauri::ipc::Response, String> {
    let root = resolve_root(&root)?;
    let p = resolve_in_root(&root, &path, true)?;
    let size = std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
    if size > 64 * 1024 * 1024 {
        return Err("This file is over 64 MB; open it in its Windows app.".into());
    }
    std::fs::read(&p)
        .map(tauri::ipc::Response::new)
        .map_err(|e| format!("{path} can't be read: {e}"))
}
