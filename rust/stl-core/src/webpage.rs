//! A model's web page read for its metadata and pictures ("Import from a web page"): what
//! most pages say about themselves (OpenGraph, JSON-LD, plain meta tags), and what the main
//! model sites show in their own markup (ported from the scrapers project: Cults3D,
//! CGTrader, Gambody). Fetching the page is the server's business: this only reads HTML.

use dom_query::Document;
use serde::Serialize;
use serde_json::Value;

/// The most pictures taken from one page.
pub const MAX_IMAGES: usize = 60;

/// What a page says about its model. Empty fields: the page did not say.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct WebModel {
    /// The page's address (after redirects).
    pub url: String,
    pub title: Option<String>,
    pub creator: Option<String>,
    /// Where the model comes from: the site's name (a model's *Type* / source).
    pub source: Option<String>,
    pub description: Option<String>,
    pub tags: Vec<String>,
    /// Picture addresses, absolute, largest known form, in page order.
    pub images: Vec<String>,
}

/// Read the page `html` found at `url`.
pub fn read(url: &str, html: &str) -> WebModel {
    let doc = Document::from(html);
    let base = url::Url::parse(url).ok();
    let mut m = generic(&doc);
    let host = base.as_ref().and_then(|u| u.host_str()).unwrap_or_default().trim_start_matches("www.").to_ascii_lowercase();
    match host.as_str() {
        h if h.ends_with("cults3d.com") => cults(&doc, &mut m),
        h if h.ends_with("cgtrader.com") => cgtrader(&doc, &mut m),
        h if h.ends_with("gambody.com") => gambody(&doc, &mut m),
        h if h.ends_with("myminifactory.com") => m.source = Some("MyMiniFactory".into()),
        h if h.ends_with("printables.com") => m.source = Some("Printables".into()),
        h if h.ends_with("thingiverse.com") => m.source = Some("Thingiverse".into()),
        h if h.ends_with("patreon.com") => m.source = Some("Patreon".into()),
        h if h.ends_with("artstation.com") => m.source = Some("ArtStation".into()),
        _ => {}
    }
    m.url = url.to_string();
    m.images = absolute(base.as_ref(), &m.images);
    m.tags = unique(m.tags.iter().map(|t| clean(t)).filter(|t| !t.is_empty() && t.chars().count() <= 100));
    m
}

/// Whitespace collapsed within lines; blank lines kept single.
fn clean(text: &str) -> String {
    let lines: Vec<String> = text.lines().map(|l| l.split_whitespace().collect::<Vec<_>>().join(" ")).collect();
    let mut out: Vec<&str> = Vec::new();
    for l in &lines {
        if l.is_empty() && out.last().is_none_or(|p| p.is_empty()) {
            continue;
        }
        out.push(l);
    }
    while out.last().is_some_and(|l| l.is_empty()) {
        out.pop();
    }
    out.join("\n")
}

fn some(text: impl AsRef<str>) -> Option<String> {
    Some(clean(text.as_ref())).filter(|t| !t.is_empty())
}

fn unique(items: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    items.into_iter().filter(|i| seen.insert(i.to_lowercase())).collect()
}

/// The `content` of the first meta tag matching one of `selectors`.
fn meta(doc: &Document, selectors: &[&str]) -> Option<String> {
    selectors.iter().find_map(|s| doc.select(s).nodes().iter().find_map(|n| n.attr("content").and_then(|c| some(&*c))))
}

fn text_of(doc: &Document, selector: &str) -> Option<String> {
    doc.select(selector).nodes().first().and_then(|n| some(&*n.text()))
}

/// OpenGraph, Twitter cards, JSON-LD and plain meta tags.
fn generic(doc: &Document) -> WebModel {
    let ld = json_ld(doc);
    let ld_str = |key: &str| ld.iter().find_map(|v| v.get(key).and_then(Value::as_str).and_then(some));
    let ld_name = |key: &str| {
        ld.iter().find_map(|v| match v.get(key)? {
            Value::String(s) => some(s),
            Value::Object(o) => o.get("name").and_then(Value::as_str).and_then(some),
            Value::Array(a) => a.iter().find_map(|x| x.get("name").and_then(Value::as_str).or(x.as_str()).and_then(some)),
            _ => None,
        })
    };
    let title = meta(doc, &["meta[property='og:title']", "meta[name='twitter:title']"]).or_else(|| ld_str("name")).or_else(|| text_of(doc, "h1")).or_else(|| text_of(doc, "title"));
    let description = ld_str("description").or_else(|| meta(doc, &["meta[property='og:description']", "meta[name='description']", "meta[name='twitter:description']"]));
    let creator = ld_name("author").or_else(|| ld_name("creator")).or_else(|| ld_name("brand")).or_else(|| meta(doc, &["meta[name='author']", "meta[property='article:author']"]));
    let source = meta(doc, &["meta[property='og:site_name']"]);
    let mut tags: Vec<String> = Vec::new();
    if let Some(k) = meta(doc, &["meta[name='keywords']"]) {
        tags.extend(k.split(',').map(str::to_string));
    }
    for v in &ld {
        match v.get("keywords") {
            Some(Value::String(s)) => tags.extend(s.split(',').map(str::to_string)),
            Some(Value::Array(a)) => tags.extend(a.iter().filter_map(Value::as_str).map(str::to_string)),
            _ => {}
        }
    }
    let mut images: Vec<String> = Vec::new();
    for s in ["meta[property='og:image']", "meta[property='og:image:url']", "meta[property='og:image:secure_url']", "meta[name='twitter:image']"] {
        images.extend(doc.select(s).nodes().iter().filter_map(|n| n.attr("content").map(|c| c.trim().to_string())));
    }
    for v in &ld {
        collect_ld_images(v.get("image"), &mut images);
    }
    WebModel { title, creator, source, description, tags, images, ..Default::default() }
}

fn collect_ld_images(v: Option<&Value>, out: &mut Vec<String>) {
    match v {
        Some(Value::String(s)) => out.push(s.clone()),
        Some(Value::Array(a)) => a.iter().for_each(|x| collect_ld_images(Some(x), out)),
        Some(Value::Object(o)) => {
            if let Some(u) = o.get("contentUrl").or_else(|| o.get("url")).and_then(Value::as_str) {
                out.push(u.to_string());
            }
        }
        _ => {}
    }
}

/// The page's JSON-LD objects (each `@graph` item counted on its own), products and
/// creative works first.
fn json_ld(doc: &Document) -> Vec<Value> {
    let mut out = Vec::new();
    for n in doc.select("script[type='application/ld+json']").nodes() {
        let Ok(v) = serde_json::from_str::<Value>(n.text().trim()) else { continue };
        let mut push = |v: Value| match v {
            Value::Array(a) => out.extend(a),
            Value::Object(mut o) => match o.remove("@graph") {
                Some(Value::Array(g)) => out.extend(g),
                _ => out.push(Value::Object(o)),
            },
            _ => {}
        };
        push(v);
    }
    let rank = |v: &Value| {
        let t = v.get("@type").map(|t| t.to_string()).unwrap_or_default();
        if ["Product", "3DModel", "CreativeWork", "VisualArtwork"].iter().any(|k| t.contains(k)) { 0 } else { 1 }
    };
    out.sort_by_key(rank);
    out
}

/// `images` resolved against the page, http(s) only, without repeats, at most [`MAX_IMAGES`].
fn absolute(base: Option<&url::Url>, images: &[String]) -> Vec<String> {
    let resolved = images.iter().filter_map(|i| {
        let u = match base {
            Some(b) => b.join(i.trim()).ok()?,
            None => url::Url::parse(i.trim()).ok()?,
        };
        matches!(u.scheme(), "http" | "https").then(|| u.to_string())
    });
    let mut seen = std::collections::HashSet::new();
    resolved.filter(|u| seen.insert(u.clone())).take(MAX_IMAGES).collect()
}

/// The pictures in the attribute `attr` of the nodes `selector`, in their largest form
/// (\`_xs\` thumbnails named as the full picture; the first URL of a srcset).
fn pictures(doc: &Document, selector: &str, attrs: &[&str]) -> Vec<String> {
    doc.select(selector)
        .nodes()
        .iter()
        .filter_map(|n| attrs.iter().find_map(|a| n.attr(a)))
        .filter_map(|v| v.split(',').next().and_then(|s| s.split_whitespace().next()).map(|s| s.replace("_xs", "")))
        .collect()
}

/// Site pictures first: the page's own gallery is larger than its share picture.
fn prefer(m: &mut WebModel, found: Vec<String>) {
    if !found.is_empty() {
        let mut all = found;
        all.append(&mut m.images);
        m.images = all;
    }
}

fn cults(doc: &Document, m: &mut WebModel) {
    m.source = Some("Cults3D".into());
    if let Some(t) = text_of(doc, "h1.t0") {
        m.title = Some(t);
    }
    if let Some(a) = text_of(doc, "h3.card__title--secondary a") {
        m.creator = Some(a);
    }
    if let Some(d) = text_of(doc, "div.rich") {
        m.description = Some(d);
    }
    m.tags.extend(doc.select("a[rel='tag']").nodes().iter().map(|n| n.text().to_string()));
    prefer(m, pictures(doc, "div[data-controller='picker slides'] button source", &["srcset", "data-srcset"]));
}

fn cgtrader(doc: &Document, m: &mut WebModel) {
    m.source = Some("CGTrader".into());
    if let Some(t) = text_of(doc, "h1.product-header__title") {
        m.title = Some(t);
    }
    if let Some(a) = text_of(doc, "div.username") {
        m.creator = Some(a);
    }
    if let Some(d) = text_of(doc, "div.product-description") {
        m.description = Some(d);
    }
    m.tags.extend(doc.select("li.label").nodes().iter().map(|n| n.text().to_string()));
    prefer(m, pictures(doc, "div.product-carousel__thumbs img", &["data-src", "src"]));
}

fn gambody(doc: &Document, m: &mut WebModel) {
    m.source = Some("Gambody".into());
    // "Dragon 3D Printing Figurine | Assembly" → "Dragon"
    if let Some(t) = m.title.take() {
        m.title = some(t.split(" 3D").next().unwrap_or(&t));
    }
    if let Some(a) = text_of(doc, "div.dnamePrt a") {
        m.creator = Some(a);
    }
    if let Some(d) = text_of(doc, "#description-block") {
        m.description = Some(d);
    }
    if let Some(t) = text_of(doc, "p.cloudTags") {
        m.tags.extend(t.split(',').map(str::to_string));
    }
    prefer(m, pictures(doc, "div[data-image-url]", &["data-image-url"]));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opengraph_and_json_ld_are_read() {
        let html = r#"<html><head><title>Dragon | Shop</title>
            <meta property="og:title" content="  Red   Dragon ">
            <meta property="og:site_name" content="Shop">
            <meta property="og:image" content="/img/dragon.jpg">
            <meta property="og:image" content="https://cdn.example/dragon2.png">
            <meta name="keywords" content="dragon, fantasy, , dragon">
            <script type="application/ld+json">{"@context":"https://schema.org","@graph":[
              {"@type":"WebSite","name":"Shop"},
              {"@type":"Product","name":"Red Dragon","description":"A dragon.\n\n\nPrinted at 32mm.",
               "brand":{"@type":"Brand","name":"Dragon Studio"},"image":["https://cdn.example/dragon2.png",{"@type":"ImageObject","url":"https://cdn.example/3.webp"}],
               "keywords":["Miniature"]}]}</script>
            </head><body><h1>ignored</h1></body></html>"#;
        let m = read("https://www.shop.example/models/red-dragon", html);
        assert_eq!(m.title.as_deref(), Some("Red Dragon"));
        assert_eq!(m.creator.as_deref(), Some("Dragon Studio"));
        assert_eq!(m.source.as_deref(), Some("Shop"));
        assert_eq!(m.description.as_deref(), Some("A dragon.\n\nPrinted at 32mm."));
        assert_eq!(m.tags, ["dragon", "fantasy", "Miniature"]);
        assert_eq!(m.images, ["https://www.shop.example/img/dragon.jpg", "https://cdn.example/dragon2.png", "https://cdn.example/3.webp"]);
        assert_eq!(m.url, "https://www.shop.example/models/red-dragon");
    }

    #[test]
    fn a_bare_page_gives_its_title_and_nothing_else() {
        let m = read("http://example.org/", "<title> Just a page </title><img src='x.png'><meta property='og:image' content='javascript:alert(1)'>");
        assert_eq!(m.title.as_deref(), Some("Just a page"));
        assert_eq!((m.creator, m.description, m.tags.len()), (None, None, 0));
        assert!(m.images.is_empty(), "only http(s) pictures: {:?}", m.images);
    }

    #[test]
    fn cults_pages_are_read_from_their_markup() {
        let html = r#"<meta property="og:title" content="Knight 3D model">
            <h1 class="t0"> Knight </h1>
            <h3 class="card__title--secondary"><a href="/u/sculptor">Sculptor</a></h3>
            <div class="rich"><p>A knight.</p><p>Supported.</p></div>
            <a rel="tag" href="/t/knight">knight</a><a rel="tag" href="/t/fantasy">fantasy</a>
            <div data-controller="picker slides">
              <button><picture><source srcset="https://images.cults3d.com/a.webp 1x, https://images.cults3d.com/a@2.webp 2x"></picture></button>
              <button><picture><source data-srcset="https://images.cults3d.com/b.webp"></picture></button>
            </div>"#;
        let m = read("https://cults3d.com/en/3d-model/game/knight", html);
        assert_eq!(m.title.as_deref(), Some("Knight"));
        assert_eq!(m.creator.as_deref(), Some("Sculptor"));
        assert_eq!(m.source.as_deref(), Some("Cults3D"));
        assert_eq!(m.description.as_deref(), Some("A knight.Supported."));
        assert_eq!(m.tags, ["knight", "fantasy"]);
        assert_eq!(m.images, ["https://images.cults3d.com/a.webp", "https://images.cults3d.com/b.webp"]);
    }

    #[test]
    fn cgtrader_and_gambody_pages_are_read_from_their_markup() {
        let cg = r#"<h1 class="product-header__title" itemprop="name">Orc Warrior</h1><div class="username">orcmaker</div>
            <div class="product-description">Big orc.</div><ul><li class="label">orc</li><li class="label">warrior</li></ul>
            <div class="product-carousel__thumbs"><img data-src="https://img.cgtrader.com/items/1/orc_xs.jpg"></div>"#;
        let m = read("https://www.cgtrader.com/3d-print-models/miniatures/orc", cg);
        assert_eq!((m.title.as_deref(), m.creator.as_deref(), m.source.as_deref()), (Some("Orc Warrior"), Some("orcmaker"), Some("CGTrader")));
        assert_eq!(m.tags, ["orc", "warrior"]);
        assert_eq!(m.images, ["https://img.cgtrader.com/items/1/orc.jpg"]);

        let gb = r#"<meta property="og:title" content="Dragon 3D Printing Figurine | Assembly">
            <div class="dnamePrt">by <a href="/u/1">Gambody Team</a></div><div id="description-block"> Huge dragon. </div>
            <p class="cloudTags">dragon, fantasy</p><div data-image-url="https://www.gambody.com/storage/d_xs.jpg"></div>"#;
        let m = read("https://www.gambody.com/3d-models/dragon", gb);
        assert_eq!((m.title.as_deref(), m.creator.as_deref(), m.description.as_deref()), (Some("Dragon"), Some("Gambody Team"), Some("Huge dragon.")));
        assert_eq!(m.tags, ["dragon", "fantasy"]);
        assert_eq!(m.images, ["https://www.gambody.com/storage/d.jpg"]);
    }
}
