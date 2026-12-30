//! HTML's element interfaces (HTML §3.2.8, §4): HTMLElement and the per-element interfaces with their
//! reflected content attributes (§2.6.1), `dataset` (DOMStringMap over `data-*`), form-control values
//! (the dirty value / dirty checkedness flags), anchors' URL decomposition (HTMLHyperlinkElementUtils),
//! `template.content`, `script.text`, and HTMLMediaElement over Aether's `media` registry (play, pause,
//! seeking, muting through Stria on the bus).

use super::dom::{self, attr_value, iface, register_iface, remove_attr, set_attr, this_element, with_doc, wrap};
use super::idl::*;
use super::page;
use html_core::{url, Namespace, NodeId};
use js_core::vm::*;

/// tag → HTML interface (HTML §4 element index). Hyphenated names are custom elements (HTMLElement).
pub fn interface_for_tag(tag: &str) -> &'static str {
    match tag {
        "a" => "HTMLAnchorElement",
        "area" => "HTMLAreaElement",
        "audio" => "HTMLAudioElement",
        "base" => "HTMLBaseElement",
        "blockquote" | "q" => "HTMLQuoteElement",
        "body" => "HTMLBodyElement",
        "br" => "HTMLBRElement",
        "button" => "HTMLButtonElement",
        "canvas" => "HTMLCanvasElement",
        "caption" => "HTMLTableCaptionElement",
        "col" | "colgroup" => "HTMLTableColElement",
        "data" => "HTMLDataElement",
        "datalist" => "HTMLDataListElement",
        "del" | "ins" => "HTMLModElement",
        "details" => "HTMLDetailsElement",
        "dialog" => "HTMLDialogElement",
        "dir" => "HTMLDirectoryElement",
        "div" => "HTMLDivElement",
        "dl" => "HTMLDListElement",
        "embed" => "HTMLEmbedElement",
        "fieldset" => "HTMLFieldSetElement",
        "font" => "HTMLFontElement",
        "form" => "HTMLFormElement",
        "frame" => "HTMLFrameElement",
        "frameset" => "HTMLFrameSetElement",
        "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => "HTMLHeadingElement",
        "head" => "HTMLHeadElement",
        "hr" => "HTMLHRElement",
        "html" => "HTMLHtmlElement",
        "iframe" => "HTMLIFrameElement",
        "img" => "HTMLImageElement",
        "input" => "HTMLInputElement",
        "label" => "HTMLLabelElement",
        "legend" => "HTMLLegendElement",
        "li" => "HTMLLIElement",
        "link" => "HTMLLinkElement",
        "map" => "HTMLMapElement",
        "marquee" => "HTMLMarqueeElement",
        "menu" => "HTMLMenuElement",
        "meta" => "HTMLMetaElement",
        "meter" => "HTMLMeterElement",
        "object" => "HTMLObjectElement",
        "ol" => "HTMLOListElement",
        "optgroup" => "HTMLOptGroupElement",
        "option" => "HTMLOptionElement",
        "output" => "HTMLOutputElement",
        "p" => "HTMLParagraphElement",
        "param" => "HTMLParamElement",
        "picture" => "HTMLPictureElement",
        "pre" | "listing" | "xmp" => "HTMLPreElement",
        "progress" => "HTMLProgressElement",
        "script" => "HTMLScriptElement",
        "search" => "HTMLElement",
        "select" => "HTMLSelectElement",
        "slot" => "HTMLSlotElement",
        "source" => "HTMLSourceElement",
        "span" => "HTMLSpanElement",
        "style" => "HTMLStyleElement",
        "table" => "HTMLTableElement",
        "tbody" | "thead" | "tfoot" => "HTMLTableSectionElement",
        "td" | "th" => "HTMLTableCellElement",
        "template" => "HTMLTemplateElement",
        "textarea" => "HTMLTextAreaElement",
        "time" => "HTMLTimeElement",
        "title" => "HTMLTitleElement",
        "tr" => "HTMLTableRowElement",
        "track" => "HTMLTrackElement",
        "ul" => "HTMLUListElement",
        "video" => "HTMLVideoElement",
        "abbr" | "address" | "article" | "aside" | "b" | "basefont" | "bdi" | "bdo" | "center" | "cite" | "code"
        | "dd" | "dfn" | "dt" | "em" | "figcaption" | "figure" | "footer" | "header" | "hgroup" | "i" | "kbd"
        | "main" | "mark" | "nav" | "noscript" | "noembed" | "noframes" | "plaintext" | "rb" | "rp" | "rt" | "rtc"
        | "ruby" | "s" | "samp" | "section" | "small" | "strike" | "strong" | "sub" | "summary" | "sup" | "tt"
        | "u" | "var" | "wbr" | "acronym" | "big" | "nobr" => "HTMLElement",
        other if other.contains('-') => "HTMLElement",
        _ => "HTMLUnknownElement",
    }
}

/// Every HTML element interface, its parent (HTMLElement unless noted).
const ELEMENT_IFACES: &[(&str, &str)] = &[
    ("HTMLAnchorElement", "HTMLElement"),
    ("HTMLAreaElement", "HTMLElement"),
    ("HTMLBaseElement", "HTMLElement"),
    ("HTMLQuoteElement", "HTMLElement"),
    ("HTMLBodyElement", "HTMLElement"),
    ("HTMLBRElement", "HTMLElement"),
    ("HTMLButtonElement", "HTMLElement"),
    ("HTMLCanvasElement", "HTMLElement"),
    ("HTMLTableCaptionElement", "HTMLElement"),
    ("HTMLTableColElement", "HTMLElement"),
    ("HTMLDataElement", "HTMLElement"),
    ("HTMLDataListElement", "HTMLElement"),
    ("HTMLModElement", "HTMLElement"),
    ("HTMLDetailsElement", "HTMLElement"),
    ("HTMLDialogElement", "HTMLElement"),
    ("HTMLDirectoryElement", "HTMLElement"),
    ("HTMLDivElement", "HTMLElement"),
    ("HTMLDListElement", "HTMLElement"),
    ("HTMLEmbedElement", "HTMLElement"),
    ("HTMLFieldSetElement", "HTMLElement"),
    ("HTMLFontElement", "HTMLElement"),
    ("HTMLFormElement", "HTMLElement"),
    ("HTMLFrameElement", "HTMLElement"),
    ("HTMLFrameSetElement", "HTMLElement"),
    ("HTMLHeadingElement", "HTMLElement"),
    ("HTMLHeadElement", "HTMLElement"),
    ("HTMLHRElement", "HTMLElement"),
    ("HTMLHtmlElement", "HTMLElement"),
    ("HTMLIFrameElement", "HTMLElement"),
    ("HTMLImageElement", "HTMLElement"),
    ("HTMLInputElement", "HTMLElement"),
    ("HTMLLabelElement", "HTMLElement"),
    ("HTMLLegendElement", "HTMLElement"),
    ("HTMLLIElement", "HTMLElement"),
    ("HTMLLinkElement", "HTMLElement"),
    ("HTMLMapElement", "HTMLElement"),
    ("HTMLMarqueeElement", "HTMLElement"),
    ("HTMLMenuElement", "HTMLElement"),
    ("HTMLMetaElement", "HTMLElement"),
    ("HTMLMeterElement", "HTMLElement"),
    ("HTMLObjectElement", "HTMLElement"),
    ("HTMLOListElement", "HTMLElement"),
    ("HTMLOptGroupElement", "HTMLElement"),
    ("HTMLOptionElement", "HTMLElement"),
    ("HTMLOutputElement", "HTMLElement"),
    ("HTMLParagraphElement", "HTMLElement"),
    ("HTMLParamElement", "HTMLElement"),
    ("HTMLPictureElement", "HTMLElement"),
    ("HTMLPreElement", "HTMLElement"),
    ("HTMLProgressElement", "HTMLElement"),
    ("HTMLScriptElement", "HTMLElement"),
    ("HTMLSelectElement", "HTMLElement"),
    ("HTMLSlotElement", "HTMLElement"),
    ("HTMLSourceElement", "HTMLElement"),
    ("HTMLSpanElement", "HTMLElement"),
    ("HTMLStyleElement", "HTMLElement"),
    ("HTMLTableElement", "HTMLElement"),
    ("HTMLTableSectionElement", "HTMLElement"),
    ("HTMLTableCellElement", "HTMLElement"),
    ("HTMLTemplateElement", "HTMLElement"),
    ("HTMLTextAreaElement", "HTMLElement"),
    ("HTMLTimeElement", "HTMLElement"),
    ("HTMLTitleElement", "HTMLElement"),
    ("HTMLTableRowElement", "HTMLElement"),
    ("HTMLTrackElement", "HTMLElement"),
    ("HTMLUListElement", "HTMLElement"),
    ("HTMLUnknownElement", "HTMLElement"),
    ("HTMLMediaElement", "HTMLElement"),
    ("HTMLAudioElement", "HTMLMediaElement"),
    ("HTMLVideoElement", "HTMLMediaElement"),
];

/// Reflected attributes (HTML §2.6.1): (interface, IDL name, content attribute, kind). Kinds: `s`
/// DOMString, `b` boolean, `u` URL (USVString reflecting a URL), `l` long (default 0), `n` non-negative
/// long (default -1 → absent), `p` unsigned long (default 0), `1` unsigned long default 1 (colSpan,
/// rowSpan, size), `e` enumerated lowercase (limited) with default after `:` in the attribute field.
const REFLECT: &[(&str, &str, &str, char)] = &[
    ("HTMLElement", "title", "title", 's'),
    ("HTMLElement", "lang", "lang", 's'),
    ("HTMLElement", "dir", "dir", 'e'),
    ("HTMLElement", "hidden", "hidden", 'b'),
    ("HTMLElement", "inert", "inert", 'b'),
    ("HTMLElement", "accessKey", "accesskey", 's'),
    ("HTMLElement", "autofocus", "autofocus", 'b'),
    ("HTMLElement", "nonce", "nonce", 's'),
    ("HTMLAnchorElement", "target", "target", 's'),
    ("HTMLAnchorElement", "download", "download", 's'),
    ("HTMLAnchorElement", "ping", "ping", 's'),
    ("HTMLAnchorElement", "rel", "rel", 's'),
    ("HTMLAnchorElement", "hreflang", "hreflang", 's'),
    ("HTMLAnchorElement", "type", "type", 's'),
    ("HTMLAnchorElement", "name", "name", 's'),
    ("HTMLAreaElement", "alt", "alt", 's'),
    ("HTMLAreaElement", "coords", "coords", 's'),
    ("HTMLAreaElement", "shape", "shape", 's'),
    ("HTMLAreaElement", "target", "target", 's'),
    ("HTMLAreaElement", "rel", "rel", 's'),
    ("HTMLBaseElement", "target", "target", 's'),
    ("HTMLQuoteElement", "cite", "cite", 'u'),
    ("HTMLModElement", "cite", "cite", 'u'),
    ("HTMLModElement", "dateTime", "datetime", 's'),
    ("HTMLButtonElement", "disabled", "disabled", 'b'),
    ("HTMLButtonElement", "name", "name", 's'),
    ("HTMLButtonElement", "value", "value", 's'),
    ("HTMLButtonElement", "formAction", "formaction", 'u'),
    ("HTMLButtonElement", "formNoValidate", "formnovalidate", 'b'),
    ("HTMLButtonElement", "formTarget", "formtarget", 's'),
    ("HTMLCanvasElement", "width", "width", 'p'),
    ("HTMLCanvasElement", "height", "height", 'p'),
    ("HTMLTableColElement", "span", "span", 'C'),
    ("HTMLDataElement", "value", "value", 's'),
    ("HTMLDetailsElement", "open", "open", 'b'),
    ("HTMLDetailsElement", "name", "name", 's'),
    ("HTMLDialogElement", "open", "open", 'b'),
    ("HTMLEmbedElement", "src", "src", 'u'),
    ("HTMLEmbedElement", "type", "type", 's'),
    ("HTMLEmbedElement", "width", "width", 's'),
    ("HTMLEmbedElement", "height", "height", 's'),
    ("HTMLFieldSetElement", "disabled", "disabled", 'b'),
    ("HTMLFieldSetElement", "name", "name", 's'),
    ("HTMLFormElement", "acceptCharset", "accept-charset", 's'),
    ("HTMLFormElement", "action", "action", 'u'),
    ("HTMLFormElement", "autocomplete", "autocomplete", 's'),
    ("HTMLFormElement", "name", "name", 's'),
    ("HTMLFormElement", "noValidate", "novalidate", 'b'),
    ("HTMLFormElement", "target", "target", 's'),
    ("HTMLFormElement", "rel", "rel", 's'),
    ("HTMLHtmlElement", "version", "version", 's'),
    ("HTMLIFrameElement", "src", "src", 'u'),
    ("HTMLIFrameElement", "srcdoc", "srcdoc", 's'),
    ("HTMLIFrameElement", "name", "name", 's'),
    ("HTMLIFrameElement", "allow", "allow", 's'),
    ("HTMLIFrameElement", "allowFullscreen", "allowfullscreen", 'b'),
    ("HTMLIFrameElement", "width", "width", 's'),
    ("HTMLIFrameElement", "height", "height", 's'),
    ("HTMLImageElement", "alt", "alt", 's'),
    ("HTMLImageElement", "src", "src", 'u'),
    ("HTMLImageElement", "srcset", "srcset", 's'),
    ("HTMLImageElement", "sizes", "sizes", 's'),
    ("HTMLImageElement", "useMap", "usemap", 's'),
    ("HTMLImageElement", "isMap", "ismap", 'b'),
    ("HTMLImageElement", "width", "width", 'p'),
    ("HTMLImageElement", "height", "height", 'p'),
    ("HTMLImageElement", "name", "name", 's'),
    ("HTMLImageElement", "align", "align", 's'),
    ("HTMLImageElement", "border", "border", 's'),
    ("HTMLImageElement", "longDesc", "longdesc", 'u'),
    ("HTMLImageElement", "loading", "loading", 's'),
    ("HTMLImageElement", "decoding", "decoding", 's'),
    ("HTMLInputElement", "accept", "accept", 's'),
    ("HTMLInputElement", "alt", "alt", 's'),
    ("HTMLInputElement", "autocomplete", "autocomplete", 's'),
    ("HTMLInputElement", "defaultChecked", "checked", 'b'),
    ("HTMLInputElement", "dirName", "dirname", 's'),
    ("HTMLInputElement", "disabled", "disabled", 'b'),
    ("HTMLInputElement", "formAction", "formaction", 'u'),
    ("HTMLInputElement", "formNoValidate", "formnovalidate", 'b'),
    ("HTMLInputElement", "formTarget", "formtarget", 's'),
    ("HTMLInputElement", "max", "max", 's'),
    ("HTMLInputElement", "maxLength", "maxlength", 'n'),
    ("HTMLInputElement", "min", "min", 's'),
    ("HTMLInputElement", "minLength", "minlength", 'n'),
    ("HTMLInputElement", "multiple", "multiple", 'b'),
    ("HTMLInputElement", "name", "name", 's'),
    ("HTMLInputElement", "pattern", "pattern", 's'),
    ("HTMLInputElement", "placeholder", "placeholder", 's'),
    ("HTMLInputElement", "readOnly", "readonly", 'b'),
    ("HTMLInputElement", "required", "required", 'b'),
    ("HTMLInputElement", "size", "size", '1'),
    ("HTMLInputElement", "src", "src", 'u'),
    ("HTMLInputElement", "step", "step", 's'),
    ("HTMLInputElement", "defaultValue", "value", 's'),
    ("HTMLLabelElement", "htmlFor", "for", 's'),
    ("HTMLLIElement", "value", "value", 'l'),
    ("HTMLLinkElement", "href", "href", 'u'),
    ("HTMLLinkElement", "crossOrigin", "crossorigin", 's'),
    ("HTMLLinkElement", "rel", "rel", 's'),
    ("HTMLLinkElement", "media", "media", 's'),
    ("HTMLLinkElement", "hreflang", "hreflang", 's'),
    ("HTMLLinkElement", "type", "type", 's'),
    ("HTMLLinkElement", "as", "as", 's'),
    ("HTMLLinkElement", "integrity", "integrity", 's'),
    ("HTMLLinkElement", "disabled", "disabled", 'b'),
    ("HTMLMapElement", "name", "name", 's'),
    ("HTMLMetaElement", "name", "name", 's'),
    ("HTMLMetaElement", "httpEquiv", "http-equiv", 's'),
    ("HTMLMetaElement", "content", "content", 's'),
    ("HTMLMetaElement", "media", "media", 's'),
    ("HTMLMeterElement", "value", "value", 's'),
    ("HTMLObjectElement", "data", "data", 'u'),
    ("HTMLObjectElement", "type", "type", 's'),
    ("HTMLObjectElement", "name", "name", 's'),
    ("HTMLObjectElement", "width", "width", 's'),
    ("HTMLObjectElement", "height", "height", 's'),
    ("HTMLOListElement", "reversed", "reversed", 'b'),
    ("HTMLOListElement", "start", "start", 'l'),
    ("HTMLOListElement", "type", "type", 's'),
    ("HTMLOptGroupElement", "disabled", "disabled", 'b'),
    ("HTMLOptGroupElement", "label", "label", 's'),
    ("HTMLOptionElement", "disabled", "disabled", 'b'),
    ("HTMLOptionElement", "defaultSelected", "selected", 'b'),
    ("HTMLOutputElement", "name", "name", 's'),
    ("HTMLScriptElement", "src", "src", 'u'),
    ("HTMLScriptElement", "type", "type", 's'),
    ("HTMLScriptElement", "noModule", "nomodule", 'b'),
    ("HTMLScriptElement", "defer", "defer", 'b'),
    ("HTMLScriptElement", "crossOrigin", "crossorigin", 's'),
    ("HTMLScriptElement", "integrity", "integrity", 's'),
    ("HTMLScriptElement", "charset", "charset", 's'),
    ("HTMLScriptElement", "event", "event", 's'),
    ("HTMLScriptElement", "htmlFor", "for", 's'),
    ("HTMLSelectElement", "autocomplete", "autocomplete", 's'),
    ("HTMLSelectElement", "disabled", "disabled", 'b'),
    ("HTMLSelectElement", "multiple", "multiple", 'b'),
    ("HTMLSelectElement", "name", "name", 's'),
    ("HTMLSelectElement", "required", "required", 'b'),
    ("HTMLSlotElement", "name", "name", 's'),
    ("HTMLSourceElement", "src", "src", 'u'),
    ("HTMLSourceElement", "type", "type", 's'),
    ("HTMLSourceElement", "srcset", "srcset", 's'),
    ("HTMLSourceElement", "sizes", "sizes", 's'),
    ("HTMLSourceElement", "media", "media", 's'),
    ("HTMLStyleElement", "media", "media", 's'),
    ("HTMLStyleElement", "disabled", "disabled", 'b'),
    ("HTMLTableCellElement", "colSpan", "colspan", 'C'),
    ("HTMLTableCellElement", "rowSpan", "rowspan", 'R'),
    ("HTMLTableCellElement", "headers", "headers", 's'),
    ("HTMLTableCellElement", "abbr", "abbr", 's'),
    ("HTMLTableCellElement", "scope", "scope", 's'),
    ("HTMLTextAreaElement", "autocomplete", "autocomplete", 's'),
    ("HTMLTextAreaElement", "cols", "cols", '1'),
    ("HTMLTextAreaElement", "dirName", "dirname", 's'),
    ("HTMLTextAreaElement", "disabled", "disabled", 'b'),
    ("HTMLTextAreaElement", "maxLength", "maxlength", 'n'),
    ("HTMLTextAreaElement", "minLength", "minlength", 'n'),
    ("HTMLTextAreaElement", "name", "name", 's'),
    ("HTMLTextAreaElement", "placeholder", "placeholder", 's'),
    ("HTMLTextAreaElement", "readOnly", "readonly", 'b'),
    ("HTMLTextAreaElement", "required", "required", 'b'),
    ("HTMLTextAreaElement", "rows", "rows", '1'),
    ("HTMLTextAreaElement", "wrap", "wrap", 's'),
    ("HTMLTimeElement", "dateTime", "datetime", 's'),
    ("HTMLTrackElement", "kind", "kind", 's'),
    ("HTMLTrackElement", "src", "src", 'u'),
    ("HTMLTrackElement", "srclang", "srclang", 's'),
    ("HTMLTrackElement", "label", "label", 's'),
    ("HTMLTrackElement", "default", "default", 'b'),
    ("HTMLMediaElement", "src", "src", 'u'),
    ("HTMLMediaElement", "crossOrigin", "crossorigin", 's'),
    ("HTMLMediaElement", "preload", "preload", 's'),
    ("HTMLMediaElement", "autoplay", "autoplay", 'b'),
    ("HTMLMediaElement", "loop", "loop", 'b'),
    ("HTMLMediaElement", "controls", "controls", 'b'),
    ("HTMLMediaElement", "defaultMuted", "muted", 'b'),
    ("HTMLVideoElement", "width", "width", 'p'),
    ("HTMLVideoElement", "height", "height", 'p'),
    ("HTMLVideoElement", "poster", "poster", 'u'),
    ("HTMLVideoElement", "playsInline", "playsinline", 'b'),
    ("HTMLProgressElement", "value", "value", 's'),
    ("HTMLHeadingElement", "align", "align", 's'),
    ("HTMLParagraphElement", "align", "align", 's'),
    ("HTMLDivElement", "align", "align", 's'),
    ("HTMLTableElement", "border", "border", 's'),
    ("HTMLTableElement", "width", "width", 's'),
    ("HTMLTableElement", "cellPadding", "cellpadding", 's'),
    ("HTMLTableElement", "cellSpacing", "cellspacing", 's'),
    ("HTMLBodyElement", "bgColor", "bgcolor", 's'),
    ("HTMLBodyElement", "text", "text", 's'),
    ("HTMLBodyElement", "link", "link", 's'),
    ("HTMLFontElement", "color", "color", 's'),
    ("HTMLFontElement", "face", "face", 's'),
    ("HTMLFontElement", "size", "size", 's'),
    ("HTMLHRElement", "align", "align", 's'),
    ("HTMLHRElement", "color", "color", 's'),
    ("HTMLHRElement", "noShade", "noshade", 'b'),
    ("HTMLHRElement", "size", "size", 's'),
    ("HTMLHRElement", "width", "width", 's'),
    ("HTMLPreElement", "width", "width", 'l'),
    ("HTMLBRElement", "clear", "clear", 's'),
    ("HTMLUListElement", "type", "type", 's'),
    ("HTMLUListElement", "compact", "compact", 'b'),
    ("HTMLMarqueeElement", "behavior", "behavior", 's'),
    ("HTMLMarqueeElement", "direction", "direction", 's'),
    ("HTMLParamElement", "name", "name", 's'),
    ("HTMLParamElement", "value", "value", 's'),
];

fn reflect_spec(vm: &Vm, ctx: &CallCtx) -> (String, char) {
    let d = callee_str(vm, ctx);
    let (a, k) = d.split_once('|').unwrap_or((&d, "s"));
    (a.to_string(), k.chars().next().unwrap_or('s'))
}

/// "rules for parsing integers" (HTML §2.3.4.1).
pub fn parse_int(s: &str) -> Option<i64> {
    let t = s.trim_start_matches([' ', '\t', '\n', '\x0C', '\r']);
    let (neg, rest) = match t.as_bytes().first() {
        Some(b'-') => (true, &t[1..]),
        Some(b'+') => (false, &t[1..]),
        _ => (false, t),
    };
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.is_empty() {
        return None;
    }
    let v: i64 = digits.parse().unwrap_or(i64::MAX);
    Some(if neg { -v } else { v })
}

fn reflect_get(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let (a, k) = reflect_spec(vm, ctx);
    let v = attr_value(el, &a);
    Ok(match k {
        'b' => Value::Bool(v.is_some()),
        'u' => match v {
            Some(x) => s(&dom::resolve_url(dom::node_document(el), &x).unwrap_or(x)),
            None => s(""),
        },
        'l' => num(v.and_then(|x| parse_int(&x)).filter(|n| *n >= i32::MIN as i64 && *n <= i32::MAX as i64).unwrap_or(0) as f64),
        'n' => num(v.and_then(|x| parse_int(&x)).filter(|n| *n >= 0 && *n <= i32::MAX as i64).unwrap_or(-1) as f64),
        'p' => num(v.and_then(|x| parse_int(&x)).filter(|n| *n >= 0 && *n <= i32::MAX as i64).unwrap_or(0) as f64),
        '1' => num(v.and_then(|x| parse_int(&x)).filter(|n| *n > 0 && *n <= i32::MAX as i64).unwrap_or(1) as f64),
        // clamped to [1, 1000] (colSpan, col span) / [0, 65534] (rowSpan), HTML §4.9.11
        'C' => num(v.and_then(|x| parse_int(&x)).map(|n| n.clamp(1, 1000)).unwrap_or(1) as f64),
        'R' => num(v.and_then(|x| parse_int(&x)).map(|n| n.clamp(0, 65534)).unwrap_or(1) as f64),
        'e' => {
            // `dir`: limited to ltr/rtl/auto.
            let x = v.unwrap_or_default().to_ascii_lowercase();
            s(if matches!(x.as_str(), "ltr" | "rtl" | "auto") { &x } else { "" })
        }
        _ => s(&v.unwrap_or_default()),
    })
}

fn reflect_set(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let (a, k) = reflect_spec(vm, ctx);
    let v = arg(vm, ctx, 0);
    match k {
        'b' => {
            if vm.to_boolean(&v) {
                set_attr(vm, el, &a, "");
            } else {
                remove_attr(vm, el, &a);
            }
        }
        'l' => {
            let n = vm.to_int32(&v)?;
            set_attr(vm, el, &a, &n.to_string());
        }
        'n' => {
            let n = vm.to_int32(&v)?;
            if n < 0 {
                return throw_dom(vm, "IndexSizeError", "The value provided is negative.");
            }
            set_attr(vm, el, &a, &n.to_string());
        }
        'p' | 'C' | 'R' => {
            let n = vm.to_uint32(&v)?;
            let n = if n > i32::MAX as u32 { 0 } else { n };
            set_attr(vm, el, &a, &n.to_string());
        }
        '1' => {
            // "limited to only positive numbers": 0 throws (HTML §2.6.1).
            let n = vm.to_uint32(&v)?;
            if n == 0 {
                return throw_dom(vm, "IndexSizeError", "The value provided is 0, which is an invalid size.");
            }
            let n = if n > i32::MAX as u32 { 1 } else { n };
            set_attr(vm, el, &a, &n.to_string());
        }
        _ => {
            let x = string(vm, &v)?;
            set_attr(vm, el, &a, &x);
        }
    }
    Ok(Value::Undefined)
}

// =================================================================================================
// HTMLElement
// =================================================================================================

fn this_html(vm: &mut Vm, ctx: &CallCtx) -> JsResult<usize> {
    this_element(vm, ctx)
}

fn tag_of_el(el: usize) -> String {
    with_doc(|d| dom::local_name_in(d, el))
}

fn inner_text_get(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_html(vm, ctx)?;
    crate::ledger::record_dom("innerText-approximated-from-markup");
    Ok(s(&inner_text_of(el)))
}

/// innerText (HTML §3.2.7) approximated from markup rather than from the rendering: `<br>` is a line
/// break, block-level elements are line boundaries (`<p>` two), `script`/`style`/`head`/hidden content
/// contributes nothing, whitespace collapses like `white-space: normal`.
pub fn inner_text_of(el: usize) -> String {
    const BLOCK: &[&str] = &[
        "address", "article", "aside", "blockquote", "details", "dialog", "dd", "div", "dl", "dt", "fieldset",
        "figcaption", "figure", "footer", "form", "h1", "h2", "h3", "h4", "h5", "h6", "header", "hgroup", "hr", "li",
        "main", "nav", "ol", "pre", "section", "table", "ul", "tr", "caption", "summary",
    ];
    fn walk(d: &html_core::Document, n: NodeId, out: &mut Vec<(String, u8)>, pre: bool) {
        for c in d.children(n) {
            match d.data(c) {
                html_core::NodeData::Text(t) => {
                    if matches!(super::cssom::computed_value(n.0, "visibility").as_str(), "hidden" | "collapse") { continue; } // AETHERAUDITJSSMALLFIXES (SR1263): invisible text is not rendered text
                    if pre {
                        out.push((inner_text_transform(n, t.clone()), 0)); // AETHERTEXTINDENTFIRSTLINE (SR1282): text-transform
                    } else {
                        let mut buf = String::new();
                        let mut ws = false;
                        for ch in t.chars() {
                            if matches!(ch, ' ' | '\t' | '\n' | '\r' | '\x0C') {
                                ws = true;
                            } else {
                                if ws {
                                    buf.push(' ');
                                }
                                ws = false;
                                buf.push(ch);
                            }
                        }
                        if ws {
                            buf.push(' ');
                        }
                        out.push((inner_text_transform(n, buf), 0)); // AETHERTEXTINDENTFIRSTLINE (SR1282): text-transform
                    }
                }
                html_core::NodeData::Element(e) => {
                    let tag = e.local.as_str();
                    if matches!(tag, "script" | "style" | "head" | "template" | "noscript" | "title") || e.attr("hidden").is_some() || (super::cssom::computed_value(c.0, "display") == "none" && super::cssom::computed_value(n.0, "display") != "none") { // AETHERAUDITJSSMALLFIXES (SR1263): the root of a display:none subtree is not rendered (a not-rendered walk root keeps the markup walk)
                        continue;
                    }
                    if tag == "br" {
                        out.push(("\n".into(), 0));
                        continue;
                    }
                    let req = if tag == "p" { 2 } else if BLOCK.contains(&tag) { 1 } else { 0 };
                    if req > 0 {
                        out.push((String::new(), req));
                    }
                    if tag == "td" || tag == "th" {
                        if d.prev_sibling_element(c).is_some() {
                            out.push(("\t".into(), 0));
                        }
                    }
                    walk(d, c, out, pre || tag == "pre" || tag == "textarea");
                    if req > 0 {
                        out.push((String::new(), req));
                    }
                }
                _ => {}
            }
        }
    }
    let _ = super::cssom::computed_value(el, "display"); with_doc(|d| { // AETHERTEXTINDENTFIRSTLINE (SR1282): the same flush serves text-transform; AETHERAUDITJSSMALLFIXES (SR1263): the style flush runs here, outside the arena borrow (computed_value flushes nothing for a disconnected element); the walk's reads hit it
        let mut items: Vec<(String, u8)> = Vec::new();
        walk(d, NodeId(el), &mut items, false);
        // Collapse: spaces at line starts/ends removed, required line breaks merged (max wins).
        let mut out = String::new();
        let mut pending: u8 = 0;
        for (t, req) in items {
            if req > 0 {
                pending = pending.max(req);
                continue;
            }
            if t.is_empty() {
                continue;
            }
            let mut t = t;
            if pending > 0 && !out.is_empty() {
                while out.ends_with(' ') {
                    out.pop();
                }
                for _ in 0..pending {
                    out.push('\n');
                }
            }
            if pending > 0 || out.is_empty() || out.ends_with('\n') {
                t = t.trim_start_matches(' ').to_string();
            }
            if out.ends_with(' ') && t.starts_with(' ') {
                t = t[1..].to_string();
            }
            pending = 0;
            out.push_str(&t);
        }
        while out.ends_with(' ') {
            out.pop();
        }
        out
    })
}

fn inner_text_set(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_html(vm, ctx)?;
    let t = string_null_empty(vm, &arg(vm, ctx, 0))?;
    // HTML "rendered text fragment": line breaks become <br>.
    let doc = dom::node_document(el);
    let frag = dom::with_doc_mut(|d| d.create(html_core::NodeData::DocumentFragment).0);
    let mut first = true;
    for line in t.split('\n') {
        if !first {
            let br = dom::create_element(doc, Namespace::Html, "br");
            dom::with_doc_mut(|d| d.append(NodeId(frag), NodeId(br)));
        }
        first = false;
        if !line.is_empty() {
            let tx = dom::create_text(doc, line.trim_end_matches('\r').to_string());
            dom::with_doc_mut(|d| d.append(NodeId(frag), NodeId(tx)));
        }
    }
    dom::replace_all(vm, Some(frag), el);
    Ok(Value::Undefined)
}

fn click_op(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_html(vm, ctx)?;
    let disabled = with_doc(|d| {
        d.element(NodeId(el)).is_some_and(|e| matches!(e.local.as_str(), "button" | "input" | "select" | "textarea" | "option" | "optgroup")) && super::controls::disabled(el) // AETHERFORMSSUBMITROAD (SR1278): `controls::disabled` (fieldset-disabled, a disabled option): script click() does nothing
    });
    if !disabled {
        super::events::synthetic_click(vm, el);
    }
    Ok(Value::Undefined)
}

fn focus_op(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_html(vm, ctx)?; focus_by_script(vm, el); Ok(Value::Undefined) }
pub(super) fn focus_by_script(vm: &mut Vm, el: usize) {
    // AETHERFIT2 (SR191): HTML §6.6.3 — an inert node is not a focusable area, so `focus()` on one (a modal
    // dialog's blocked document, the dialog focusing steps included) REFUSES; it is never retargeted.
    if !dom::is_connected(el) || super::toplayer::is_inert(el) {
        return;
    }
    if !super::window::frames::script_focuses(el) { return; } focus_update(vm, Some(el)); // SR1774: a frame of another site that has not the focus does not take it; AETHERTEXTCHANGEFOCUSSYNC (SR1261): the ONE owner of the focus update steps (tail block); the engine adopts the move
}

fn blur_op(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_html(vm, ctx)?;
    if page(|p| p.focused) == Some(el) || super::window::frames::focus_is_in(el) {
        focus_update(vm, None); // AETHERTEXTCHANGEFOCUSSYNC (SR1261): commit, then blur / focusout (tail block)
    }
    Ok(Value::Undefined)
}

fn tab_index_get(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_html(vm, ctx)?;
    let v = attr_value(el, "tabindex").and_then(|x| parse_int(&x));
    let focusable = matches!(tag_of_el(el).as_str(), "a" | "button" | "input" | "select" | "textarea" | "iframe" | "summary");
    Ok(num(v.unwrap_or(if focusable { 0 } else { -1 }) as f64))
}

fn tab_index_set(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_html(vm, ctx)?;
    let n = vm.to_int32(&arg(vm, ctx, 0))?;
    set_attr(vm, el, "tabindex", &n.to_string());
    Ok(Value::Undefined)
}

fn content_editable_get(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_html(vm, ctx)?;
    Ok(s(match attr_value(el, "contenteditable").map(|v| v.to_ascii_lowercase()) {
        Some(v) if v.is_empty() || v == "true" => "true",
        Some(v) if v == "false" => "false",
        Some(v) if v == "plaintext-only" => "plaintext-only",
        _ => "inherit",
    }))
}

fn content_editable_set(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_html(vm, ctx)?;
    let v = string(vm, &arg(vm, ctx, 0))?.to_ascii_lowercase();
    match v.as_str() {
        "inherit" => remove_attr(vm, el, "contenteditable"),
        "true" | "false" | "plaintext-only" => set_attr(vm, el, "contenteditable", &v),
        _ => return throw_dom(vm, "SyntaxError", "The value provided is not one of 'true', 'false', 'plaintext-only', or 'inherit'."),
    }
    Ok(Value::Undefined)
}

fn is_content_editable(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_html(vm, ctx)?;
    let mut cur = Some(el);
    while let Some(c) = cur {
        match attr_value(c, "contenteditable").map(|v| v.to_ascii_lowercase()) {
            Some(v) if v.is_empty() || v == "true" || v == "plaintext-only" => return Ok(Value::Bool(true)),
            Some(v) if v == "false" => return Ok(Value::Bool(false)),
            _ => {}
        }
        cur = with_doc(|d| d.parent_element(NodeId(c)).map(|p| p.0));
    }
    Ok(Value::Bool(false))
}

fn draggable_get(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_html(vm, ctx)?;
    Ok(Value::Bool(match attr_value(el, "draggable").map(|v| v.to_ascii_lowercase()).as_deref() {
        Some("true") => true,
        Some("false") => false,
        _ => tag_of_el(el) == "img" || (tag_of_el(el) == "a" && attr_value(el, "href").is_some()),
    }))
}

fn draggable_set(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_html(vm, ctx)?;
    let b = vm.to_boolean(&arg(vm, ctx, 0));
    set_attr(vm, el, "draggable", if b { "true" } else { "false" });
    Ok(Value::Undefined)
}

fn spellcheck_get(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_html(vm, ctx)?;
    Ok(Value::Bool(attr_value(el, "spellcheck").map(|v| v.to_ascii_lowercase()) != Some("false".into())))
}

fn spellcheck_set(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_html(vm, ctx)?;
    let b = vm.to_boolean(&arg(vm, ctx, 0));
    set_attr(vm, el, "spellcheck", if b { "true" } else { "false" });
    Ok(Value::Undefined)
}

fn translate_get(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_html(vm, ctx)?;
    let mut cur = Some(el);
    while let Some(c) = cur {
        match attr_value(c, "translate").map(|v| v.to_ascii_lowercase()).as_deref() {
            Some("") | Some("yes") => return Ok(Value::Bool(true)),
            Some("no") => return Ok(Value::Bool(false)),
            _ => {}
        }
        cur = with_doc(|d| d.parent_element(NodeId(c)).map(|p| p.0));
    }
    Ok(Value::Bool(true))
}

fn translate_set(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_html(vm, ctx)?;
    let b = vm.to_boolean(&arg(vm, ctx, 0));
    set_attr(vm, el, "translate", if b { "yes" } else { "no" });
    Ok(Value::Undefined)
}

// ---- dataset (DOMStringMap, HTML §3.2.6.6) as a proxy over data-* attributes

thread_local! {
    static DATASET_HANDLER: std::cell::Cell<Option<Obj>> = const { std::cell::Cell::new(None) };
}

/// `data-*` attribute name for a dataset property name; None for the shape the spec rejects.
pub fn dataset_attr_name(prop: &str) -> Option<String> {
    let b = prop.as_bytes();
    for i in 0..b.len() {
        if b[i] == b'-' && b.get(i + 1).is_some_and(u8::is_ascii_lowercase) {
            return None;
        }
    }
    let mut out = String::from("data-");
    for c in prop.chars() {
        if c.is_ascii_uppercase() {
            out.push('-');
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    Some(out)
}

/// The dataset property name of a `data-*` attribute.
pub fn dataset_prop_name(attr: &str) -> Option<String> {
    let rest = attr.strip_prefix("data-")?;
    let mut out = String::new();
    let mut it = rest.chars().peekable();
    while let Some(c) = it.next() {
        if c == '-' {
            if let Some(n) = it.peek().copied() {
                if n.is_ascii_lowercase() {
                    it.next();
                    out.push(n.to_ascii_uppercase());
                    continue;
                }
            }
        }
        out.push(c);
    }
    Some(out)
}

fn dataset_get(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_html(vm, ctx)?;
    Ok(dom::cached(vm, el, dom::SO_DATASET, |vm| {
        let p = iface("DOMStringMap").unwrap().proto;
        let t = host_obj(vm, p, T_STRINGMAP, vec![num(el as f64)]);
        let handler = DATASET_HANDLER.with(|h| h.get()).unwrap();
        vm.alloc(ObjectData::new(None, Kind::Proxy(Some(Box::new(ProxyData { target: t, handler, callable: false, ctor: false, revoked: false })))))
    }))
}

fn ds_target(vm: &Vm, ctx: &CallCtx) -> Option<(Obj, usize)> {
    let t = vm.arg(ctx, 0).as_object()?;
    (tag_of(vm, t) == Some(T_STRINGMAP)).then(|| (t, slot_num(vm, t, 0) as usize))
}

fn ds_key(vm: &mut Vm, ctx: &CallCtx) -> JsResult<PropertyKey> {
    let k = vm.arg(ctx, 1);
    vm.to_property_key(&k)
}

fn ds_name(k: &PropertyKey) -> Option<String> {
    match k {
        PropertyKey::Str(s) => Some(s.to_rust()),
        PropertyKey::Index(i) => Some(i.to_string()),
        _ => None,
    }
}

fn ds_value(el: usize, name: &str) -> Option<String> {
    let a = dataset_attr_name(name)?;
    attr_value(el, &a)
}

fn ds_trap_get(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let Some((t, el)) = ds_target(vm, ctx) else { return Ok(Value::Undefined) };
    let k = ds_key(vm, ctx)?;
    if let Some(n) = ds_name(&k) {
        if let Some(v) = ds_value(el, &n) {
            return Ok(s(&v));
        }
    }
    let recv = vm.arg(ctx, 2);
    vm.get_with_receiver(t, &k, &recv)
}

fn ds_trap_set(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let Some((t, el)) = ds_target(vm, ctx) else { return Ok(Value::Bool(false)) };
    let k = ds_key(vm, ctx)?;
    let v = vm.arg(ctx, 2);
    match ds_name(&k) {
        Some(n) => {
            let Some(a) = dataset_attr_name(&n) else {
                return throw_dom(vm, "SyntaxError", &format!("'{n}' is not a valid property name."));
            };
            let val = string(vm, &v)?;
            set_attr(vm, el, &a, &val);
            Ok(Value::Bool(true))
        }
        None => {
            let r = vm.set(t, k, v, &Value::Object(t))?;
            Ok(Value::Bool(r))
        }
    }
}

fn ds_trap_has(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let Some((t, el)) = ds_target(vm, ctx) else { return Ok(Value::Bool(false)) };
    let k = ds_key(vm, ctx)?;
    if let Some(n) = ds_name(&k) {
        if ds_value(el, &n).is_some() {
            return Ok(Value::Bool(true));
        }
    }
    Ok(Value::Bool(vm.has_property(t, &k)?))
}

fn ds_trap_delete(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let Some((t, el)) = ds_target(vm, ctx) else { return Ok(Value::Bool(true)) };
    let k = ds_key(vm, ctx)?;
    if let Some(n) = ds_name(&k) {
        if let Some(a) = dataset_attr_name(&n) {
            if attr_value(el, &a).is_some() {
                remove_attr(vm, el, &a);
                return Ok(Value::Bool(true));
            }
        }
    }
    Ok(Value::Bool(vm.delete(t, &k)?))
}

fn ds_trap_own_keys(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let Some((t, el)) = ds_target(vm, ctx) else { return Ok(Value::Object(vm.new_array(Vec::new()))) };
    let mut keys: Vec<Value> = with_doc(|d| {
        d.element(NodeId(el))
            .map(|e| {
                e.attrs
                    .iter()
                    .filter(|a| a.ns == Namespace::None)
                    .filter_map(|a| dataset_prop_name(&a.local))
                    .map(|n| s(&n))
                    .collect()
            })
            .unwrap_or_default()
    });
    for k in vm.ordinary_own_keys(t) {
        keys.push(k.to_value());
    }
    Ok(Value::Object(vm.new_array(keys)))
}

fn ds_trap_gopd(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let Some((t, el)) = ds_target(vm, ctx) else { return Ok(Value::Undefined) };
    let k = ds_key(vm, ctx)?;
    if let Some(n) = ds_name(&k) {
        if let Some(v) = ds_value(el, &n) {
            let o = vm.new_plain_object();
            vm.create_data_property(o, PropertyKey::from_str("value"), s(&v))?;
            vm.create_data_property(o, PropertyKey::from_str("writable"), Value::Bool(true))?;
            vm.create_data_property(o, PropertyKey::from_str("enumerable"), Value::Bool(true))?;
            vm.create_data_property(o, PropertyKey::from_str("configurable"), Value::Bool(true))?;
            return Ok(Value::Object(o));
        }
    }
    match vm.get_own_property(t, &k)? {
        Some(d) => Ok(vm.from_property_descriptor(&d)),
        None => Ok(Value::Undefined),
    }
}

fn ds_trap_define(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let Some((t, el)) = ds_target(vm, ctx) else { return Ok(Value::Bool(false)) };
    let k = ds_key(vm, ctx)?;
    let dv = vm.arg(ctx, 2);
    let d = vm.to_property_descriptor(&dv)?;
    if let Some(n) = ds_name(&k) {
        if let Some(v) = d.value.clone() {
            let Some(a) = dataset_attr_name(&n) else {
                return throw_dom(vm, "SyntaxError", &format!("'{n}' is not a valid property name."));
            };
            let val = string(vm, &v)?;
            set_attr(vm, el, &a, &val);
            return Ok(Value::Bool(true));
        }
    }
    Ok(Value::Bool(vm.define_own_property(t, k, d)?))
}

// ---- form controls

/// The checkable kind of an `<input>` ("checkbox" / "radio").
pub fn checkable_type(n: usize) -> Option<&'static str> {
    with_doc(|d| {
        let e = d.element(NodeId(n))?;
        if e.ns != Namespace::Html || e.local != "input" {
            return None;
        }
        match e.attr("type").map(|t| t.to_ascii_lowercase()).as_deref() {
            Some("checkbox") => Some("checkbox"),
            Some("radio") => Some("radio"),
            _ => None,
        }
    })
}

pub fn checkedness(n: usize) -> bool {
    page(|p| p.checked.get(&n).copied()).unwrap_or_else(|| attr_value(n, "checked").is_some())
}

/// Sets checkedness (dirty) — and for a radio, unchecks the others of its group (HTML §4.10.5.1.16).
pub fn set_checkedness(_vm: &mut Vm, n: usize, v: bool) {
    page(|p| p.checked.insert(n, v));
    if v && checkable_type(n) == Some("radio") {
        if let Some(name) = attr_value(n, "name").filter(|x| !x.is_empty()) {
            let root = dom::root_of(n);
            let others: Vec<usize> = with_doc(|d| {
                d.descendants(NodeId(root))
                    .filter(|i| i.0 != n && d.element(*i).is_some_and(|e| e.is_html("input") && e.attr("name") == Some(name.as_str())) && super::controls::form_owner_in(d, i.0) == super::controls::form_owner_in(d, n)) // AETHERINPUTTYPINGFACTS (SR1279): a radio group is the same-name radios with the same form owner (HTML §4.10.5.1.18)
                    .map(|i| i.0)
                    .collect()
            });
            for o in others {
                if checkable_type(o) == Some("radio") {
                    page(|p| p.checked.insert(o, false)); crate::css::note_change(page(|p| p.version.wrapping_add(1)), crate::css::Change::Attribute { el: o, name: "checked".into(), old: None, new: None }); // AETHERSELECTCONTROLSTATES (SR1280): the unchecked radio re-cascades too (the version the `touch` below makes)
                }
            }
        }
    }
    super::touch();
    crate::css::note_change(page(|p| p.version), crate::css::Change::Attribute { el: n, name: "checked".into(), old: None, new: None }); // AETHERPAINTPERF2 (SR132): form state, which no selector reads (css_core matches the attribute)
}

fn input_type(el: usize) -> String {
    const KNOWN: &[&str] = &[
        "hidden", "text", "search", "tel", "url", "email", "password", "date", "month", "week", "time",
        "datetime-local", "number", "range", "color", "checkbox", "radio", "file", "submit", "image", "reset", "button",
    ];
    let t = attr_value(el, "type").unwrap_or_default().to_ascii_lowercase();
    if KNOWN.contains(&t.as_str()) { t } else { "text".into() }
}

fn input_type_get(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    Ok(s(&input_type(el)))
}

fn input_type_set(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let v = string(vm, &arg(vm, ctx, 0))?;
    set_attr(vm, el, "type", &v);
    Ok(Value::Undefined)
}

/// HTML §4.10.5.4 value sanitization for the text-like types: strip newlines.
fn sanitize(ty: &str, v: &str) -> String {
    match ty {
        "text" | "search" | "tel" | "password" => v.chars().filter(|c| *c != '\n' && *c != '\r').collect(),
        "url" | "email" => v.chars().filter(|c| *c != '\n' && *c != '\r').collect::<String>().trim().to_string(),
        "color" => {
            let l = v.to_ascii_lowercase();
            if l.len() == 7 && l.starts_with('#') && l[1..].chars().all(|c| c.is_ascii_hexdigit()) { l } else { "#000000".into() }
        }
        _ => v.to_string(),
    }
}

fn input_value_get(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let ty = input_type(el);
    if matches!(ty.as_str(), "checkbox" | "radio") {
        return Ok(s(&attr_value(el, "value").unwrap_or_else(|| "on".into())));
    }
    if matches!(ty.as_str(), "hidden" | "submit" | "image" | "reset" | "button") {
        return Ok(s(&attr_value(el, "value").unwrap_or_default()));
    }
    let v = page(|p| p.values.get(&el).cloned()).unwrap_or_else(|| attr_value(el, "value").unwrap_or_default());
    Ok(s(&sanitize(&ty, &v)))
}

fn input_value_set(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let v = string_null_empty(vm, &arg(vm, ctx, 0))?;
    let ty = input_type(el);
    if matches!(ty.as_str(), "checkbox" | "radio" | "hidden" | "submit" | "image" | "reset" | "button") {
        set_attr(vm, el, "value", &v);
        return Ok(Value::Undefined);
    }
    let v = sanitize(&ty, &v);
    page(|p| p.values.insert(el, v));
    super::touch();
    crate::css::note_change(page(|p| p.version), crate::css::Change::Attribute { el: el, name: "value".into(), old: None, new: None }); // AETHERPAINTPERF2 (SR132): form state, which no selector reads (css_core matches the attribute)
    Ok(Value::Undefined)
}

fn checked_get(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    Ok(Value::Bool(checkedness(el)))
}

fn checked_set(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let b = vm.to_boolean(&arg(vm, ctx, 0));
    set_checkedness(vm, el, b);
    Ok(Value::Undefined)
}

fn textarea_value_get(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let v = page(|p| p.values.get(&el).cloned()).unwrap_or_else(|| with_doc(|d| dom::text_content_of(d, el)));
    Ok(s(&v.replace("\r\n", "\n").replace('\r', "\n")))
}

fn textarea_value_set(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let v = string_null_empty(vm, &arg(vm, ctx, 0))?;
    page(|p| p.values.insert(el, v));
    super::touch();
    crate::css::note_change(page(|p| p.version), crate::css::Change::Attribute { el: el, name: "value".into(), old: None, new: None }); // AETHERPAINTPERF2 (SR132): form state, which no selector reads (css_core matches the attribute)
    Ok(Value::Undefined)
}

fn textarea_default_get(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    Ok(s(&with_doc(|d| dom::text_content_of(d, el))))
}

fn textarea_default_set(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let v = string_null_empty(vm, &arg(vm, ctx, 0))?;
    dom::set_text_content(vm, el, v)?;
    Ok(Value::Undefined)
}

fn options_of(select: usize) -> Vec<usize> {
    with_doc(|d| {
        d.descendants(NodeId(select)).filter(|i| d.element(*i).is_some_and(|e| e.is_html("option"))).map(|i| i.0).collect()
    })
}

fn option_selected(o: usize) -> bool {
    page(|p| p.checked.get(&o).copied()).unwrap_or_else(|| attr_value(o, "selected").is_some())
}

fn option_value(o: usize) -> String {
    attr_value(o, "value").unwrap_or_else(|| {
        let t = with_doc(|d| dom::text_content_of(d, o));
        t.split(|c: char| matches!(c, ' ' | '\t' | '\n' | '\x0C' | '\r')).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")
    })
}

/// The selected option of a single select (HTML §4.10.7 selectedness: the last selected, else the first
/// non-disabled option).
fn selected_option(select: usize) -> Option<usize> {
    let opts = options_of(select); if attr_value(select, "multiple").is_some() { return opts.into_iter().find(|&o| option_selected(o)); } // AETHERSELECTCONTROLSTATES (SR1280): a multiple select's value / selectedIndex is its FIRST selected option
    opts.iter().rev().find(|&&o| option_selected(o)).copied().or_else(|| opts.into_iter().find(|&o| attr_value(o, "disabled").is_none()))
}

fn select_value_get(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    Ok(s(&selected_option(el).map(option_value).unwrap_or_default()))
}

fn select_value_set(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let v = string(vm, &arg(vm, ctx, 0))?;
    let mut hit = false;
    for o in options_of(el) {
        let sel = !hit && option_value(o) == v;
        hit |= sel;
        page(|p| p.checked.insert(o, sel));
    }
    super::touch();
    crate::css::note_change(page(|p| p.version), crate::css::Change::Attribute { el: el, name: "selected".into(), old: None, new: None }); note_select_options(el); // AETHERSELECTCONTROLSTATES (SR1280): every option re-cascades (`option:checked`); AETHERPAINTPERF2 (SR132): form state, which no selector reads (css_core matches the attribute)
    Ok(Value::Undefined)
}

fn select_selected_index_get(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let opts = options_of(el);
    let sel = selected_option(el);
    Ok(num(sel.and_then(|s| opts.iter().position(|o| *o == s)).map(|i| i as f64).unwrap_or(-1.0)))
}

fn select_selected_index_set(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let i = vm.to_int32(&arg(vm, ctx, 0))?;
    for (k, o) in options_of(el).into_iter().enumerate() {
        page(|p| p.checked.insert(o, k as i32 == i));
    }
    super::touch();
    crate::css::note_change(page(|p| p.version), crate::css::Change::Attribute { el: el, name: "selected".into(), old: None, new: None }); note_select_options(el); // AETHERSELECTCONTROLSTATES (SR1280): every option re-cascades (`option:checked`); AETHERPAINTPERF2 (SR132): form state, which no selector reads (css_core matches the attribute)
    Ok(Value::Undefined)
}

fn select_options(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    Ok(dom::cached(vm, el, 35, |vm| dom::make_collection(vm, dom::CK_DOCFILTER, el, "options", "")))
}

fn select_length(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    Ok(num(options_of(el).len() as f64))
}

fn select_type(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    Ok(s(if attr_value(el, "multiple").is_some() { "select-multiple" } else { "select-one" }))
}

fn option_value_get(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    Ok(s(&option_value(el)))
}

fn option_value_set(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let v = string(vm, &arg(vm, ctx, 0))?;
    set_attr(vm, el, "value", &v);
    Ok(Value::Undefined)
}

fn option_text_get(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let t = with_doc(|d| dom::text_content_of(d, el));
    Ok(s(&t.split(|c: char| matches!(c, ' ' | '\t' | '\n' | '\x0C' | '\r')).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ")))
}

fn option_text_set(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let v = string(vm, &arg(vm, ctx, 0))?;
    dom::set_text_content(vm, el, v)?;
    Ok(Value::Undefined)
}

fn option_selected_get(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let sel = with_doc(|d| d.ancestors_select(el));
    Ok(Value::Bool(match sel {
        Some(s) if attr_value(s, "multiple").is_none() => selected_option(s) == Some(el),
        _ => option_selected(el),
    }))
}

fn option_selected_set(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let b = vm.to_boolean(&arg(vm, ctx, 0));
    if b {
        if let Some(sel) = with_doc(|d| d.ancestors_select(el)) {
            if attr_value(sel, "multiple").is_none() {
                for o in options_of(sel) {
                    page(|p| p.checked.insert(o, false));
                }
            }
        }
    }
    page(|p| p.checked.insert(el, b));
    super::touch();
    crate::css::note_change(page(|p| p.version), crate::css::Change::Attribute { el: el, name: "selected".into(), old: None, new: None }); note_select_options(el); // AETHERSELECTCONTROLSTATES (SR1280): every option re-cascades (`option:checked`); AETHERPAINTPERF2 (SR132): form state, which no selector reads (css_core matches the attribute)
    Ok(Value::Undefined)
}

trait SelectAncestor {
    fn ancestors_select(&self, el: usize) -> Option<usize>;
}

impl SelectAncestor for html_core::Document {
    fn ancestors_select(&self, el: usize) -> Option<usize> {
        let mut cur = self.parent_element(NodeId(el));
        while let Some(c) = cur {
            if self.element(c).is_some_and(|e| e.is_html("select")) {
                return Some(c.0);
            }
            cur = self.parent_element(c);
        }
        None
    }
}

fn form_get(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let f = with_doc(|d| {
        let mut cur = d.parent_element(NodeId(el));
        while let Some(c) = cur {
            if d.element(c).is_some_and(|e| e.is_html("form")) {
                return Some(c.0);
            }
            cur = d.parent_element(c);
        }
        None
    });
    Ok(dom::wrap_opt(vm, f))
}

fn form_method_get(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let m = attr_value(el, "method").unwrap_or_default().to_ascii_lowercase();
    Ok(s(if matches!(m.as_str(), "post" | "dialog") { &m } else { "get" }))
}

fn form_method_set(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let v = string(vm, &arg(vm, ctx, 0))?;
    set_attr(vm, el, "method", &v);
    Ok(Value::Undefined)
}

fn form_elements(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let ids: Vec<usize> = with_doc(|d| {
        d.descendants(NodeId(el))
            .filter(|i| d.element(*i).is_some_and(|e| e.ns == Namespace::Html && matches!(e.local.as_str(), "button" | "fieldset" | "input" | "object" | "output" | "select" | "textarea")))
            .map(|i| i.0)
            .collect()
    });
    Ok(dom::static_node_list(vm, ids))
}

fn form_submit(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    this_element(vm, ctx)?;
    crate::ledger::record_dom("HTMLFormElement.submit-not-navigating");
    Ok(Value::Undefined)
}

fn form_reset(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let ids: Vec<usize> = with_doc(|d| d.descendants(NodeId(el)).map(|i| i.0).collect());
    page(|p| {
        for i in ids {
            p.values.remove(&i);
            p.checked.remove(&i);
        }
    });
    super::touch();
    crate::css::note_change(page(|p| p.version), crate::css::Change::Attribute { el: el, name: "value".into(), old: None, new: None }); // AETHERPAINTPERF2 (SR132): form state, which no selector reads (css_core matches the attribute)
    Ok(Value::Undefined)
}

fn button_type_get(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let t = attr_value(el, "type").unwrap_or_default().to_ascii_lowercase();
    Ok(s(if matches!(t.as_str(), "reset" | "button") { &t } else { "submit" }))
}

fn button_type_set(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let v = string(vm, &arg(vm, ctx, 0))?;
    set_attr(vm, el, "type", &v);
    Ok(Value::Undefined)
}

// ---- anchors and areas: HTMLHyperlinkElementUtils (HTML §4.6.2)

fn href_url(el: usize) -> Option<url::Url> {
    let h = attr_value(el, "href")?;
    let abs = dom::resolve_url(dom::node_document(el), &h)?;
    url::Url::parse(&abs).ok()
}

fn hyper_get(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let part = callee_str(vm, ctx);
    let Some(u) = href_url(el) else {
        let raw = if part == "href" { attr_value(el, "href").unwrap_or_default() } else { String::new() };
        return Ok(s(&raw));
    };
    Ok(s(&url_part(&u, &part)))
}

pub fn url_part(u: &url::Url, part: &str) -> String {
    match part {
        "href" => u.href(),
        "origin" => u.origin(),
        "protocol" => u.protocol(),
        "username" => u.username().to_string(),
        "password" => u.password().to_string(),
        "host" => u.host_str(),
        "hostname" => u.hostname(),
        "port" => u.port_str(),
        "pathname" => u.pathname(),
        "search" => u.search(),
        "hash" => u.hash(),
        _ => String::new(),
    }
}

/// Applies a URL component write through the URL Standard's own setters (html_core::url, each one a basic
/// URL parse with that component's state override).
pub fn set_url_part(u: &mut url::Url, part: &str, v: &str) {
    match part {
        "protocol" => u.set_protocol(v),
        "username" => u.set_username(v),
        "password" => u.set_password(v),
        "hostname" => u.set_hostname(v),
        "host" => u.set_host(v),
        "port" => u.set_port(v),
        "pathname" => u.set_pathname(v),
        "search" => u.set_search(v),
        "hash" => u.set_hash(v),
        _ => {}
    }
}

fn hyper_set(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let part = callee_str(vm, ctx);
    let v = string(vm, &arg(vm, ctx, 0))?;
    if part == "href" {
        set_attr(vm, el, "href", &v);
        return Ok(Value::Undefined);
    }
    if let Some(mut u) = href_url(el) {
        set_url_part(&mut u, &part, &v);
        set_attr(vm, el, "href", &u.href());
    }
    Ok(Value::Undefined)
}

fn anchor_text_get(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    Ok(s(&with_doc(|d| dom::text_content_of(d, el))))
}

fn anchor_text_set(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let v = string(vm, &arg(vm, ctx, 0))?;
    dom::set_text_content(vm, el, v)?;
    Ok(Value::Undefined)
}

fn rel_list_get(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    Ok(dom::cached(vm, el, dom::SO_RELLIST, |vm| dom::make_collection(vm, dom::CK_TOKENS, el, "rel", "")))
}

// ---- script, template, image, canvas, label

fn script_text_get(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let t = with_doc(|d| d.children(NodeId(el)).filter_map(|c| match d.data(c) {
        html_core::NodeData::Text(t) => Some(t.clone()),
        _ => None,
    }).collect::<String>());
    Ok(s(&t))
}

fn script_text_set(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let v = string(vm, &arg(vm, ctx, 0))?;
    dom::set_text_content(vm, el, v)?;
    Ok(Value::Undefined)
}

fn script_async_get(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    // "force async" applies to script-created (non-parser-inserted) elements without the attribute.
    let forced = page(|p| !p.parser_inserted.contains(&el) && !p.async_cleared.contains(&el));
    Ok(Value::Bool(attr_value(el, "async").is_some() || forced))
}

fn script_async_set(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let b = vm.to_boolean(&arg(vm, ctx, 0));
    page(|p| p.async_cleared.insert(el));
    if b {
        set_attr(vm, el, "async", "");
    } else {
        remove_attr(vm, el, "async");
    }
    Ok(Value::Undefined)
}

// ---- tables (HTML §4.9)

fn table_coll(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let which = callee_str(vm, ctx);
    let so = match which.as_str() {
        "rows" => 30,
        "tbodies" => 31,
        "srows" => 32,
        "cells" => 33,
        _ => 34,
    };
    Ok(dom::cached(vm, el, so, |vm| dom::make_collection(vm, dom::CK_DOCFILTER, el, &which, "")))
}

fn first_child_tag(el: usize, tag: &str) -> Option<usize> {
    with_doc(|d| d.children(NodeId(el)).find(|c| d.element(*c).is_some_and(|e| e.is_html(tag))).map(|c| c.0))
}

fn table_part(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let which = callee_str(vm, ctx);
    let hit = first_child_tag(el, &which);
    Ok(dom::wrap_opt(vm, hit))
}

/// Where HTML §4.9.1 puts a table's `which` part: a caption is "the first node of the table element"; a thead
/// goes "immediately before the first element in the table element that is neither a caption element nor a
/// colgroup element, if any, or at the end"; a tfoot "at the end".
fn table_part_reference(el: usize, which: &str) -> Option<usize> {
    with_doc(|d| match which {
        "caption" => d.first_child(NodeId(el)).map(|c| c.0),
        "thead" => d.children(NodeId(el)).find(|c| d.element(*c).is_some_and(|e| !e.is_html("caption") && !e.is_html("colgroup"))).map(|c| c.0),
        _ => None,
    })
}

/// The `caption` / `tHead` / `tFoot` setters (HTML §4.9.1): the value's IDL type is
/// `HTMLTableCaptionElement?` / `HTMLTableSectionElement?` (anything else is a TypeError); a section that is not
/// the right one is a HierarchyRequestError; the first such child is removed and the value inserted in its place
/// (see [`table_part_reference`]).
fn table_part_set(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let which = callee_str(vm, ctx);
    let (iface_name, prop, tags): (&str, &str, &[&str]) = match which.as_str() {
        "caption" => ("HTMLTableCaptionElement", "caption", &["caption"]),
        "thead" => ("HTMLTableSectionElement", "tHead", &["thead", "tbody", "tfoot"]),
        _ => ("HTMLTableSectionElement", "tFoot", &["thead", "tbody", "tfoot"]),
    };
    let v = arg(vm, ctx, 0);
    let new = if matches!(v, Value::Null) {
        None
    } else {
        match dom::node_of(vm, &v) {
            Some(n) if with_doc(|d| tags.iter().any(|t| dom::is_html_tag(d, n, t))) => Some(n),
            _ => return vm.throw_type(&format!("Failed to set the '{prop}' property on 'HTMLTableElement': The provided value is not of type '{iface_name}'.")),
        }
    };
    if let Some(n) = new {
        if !with_doc(|d| dom::is_html_tag(d, n, &which)) {
            return throw_dom(vm, "HierarchyRequestError", &format!("Failed to set the '{prop}' property on 'HTMLTableElement': Not a {which} element."));
        }
    }
    if let Some(old) = first_child_tag(el, &which) {
        dom::remove(vm, old);
    }
    if let Some(n) = new {
        let reference = table_part_reference(el, &which);
        dom::pre_insert(vm, n, el, reference)?;
    }
    Ok(Value::Undefined)
}

/// `createCaption()` / `createTHead()` / `createTFoot()`: the first such child, or a new one inserted where
/// [`table_part_reference`] says.
fn table_create_part(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let which = callee_str(vm, ctx);
    if let Some(n) = first_child_tag(el, &which) {
        return Ok(wrap(vm, n));
    }
    let n = dom::create_element(dom::node_document(el), Namespace::Html, &which);
    let reference = table_part_reference(el, &which);
    dom::insert(vm, n, el, reference);
    Ok(wrap(vm, n))
}

/// `deleteCaption()` / `deleteTHead()` / `deleteTFoot()`: remove the first such child, if any.
fn table_delete_part(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let which = callee_str(vm, ctx);
    if let Some(n) = first_child_tag(el, &which) {
        dom::remove(vm, n);
    }
    Ok(Value::Undefined)
}

/// `createTBody()`: a new tbody "immediately after the last tbody element child in the table element, if any, or
/// at the end of the table element".
fn table_create_tbody(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let n = dom::create_element(dom::node_document(el), Namespace::Html, "tbody");
    let reference = with_doc(|d| {
        let last = d.children(NodeId(el)).filter(|c| d.element(*c).is_some_and(|e| e.is_html("tbody"))).last();
        last.and_then(|l| d.next_sibling(l)).map(|c| c.0)
    });
    dom::insert(vm, n, el, reference);
    Ok(wrap(vm, n))
}

fn index_in(parent_list: Vec<usize>, el: usize) -> f64 {
    parent_list.iter().position(|x| *x == el).map(|i| i as f64).unwrap_or(-1.0)
}

fn row_index(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let which = callee_str(vm, ctx);
    let parent = dom::parent_of(el);
    let Some(parent) = parent else { return Ok(num(-1.0)) };
    if which == "section" {
        let rows: Vec<usize> = with_doc(|d| d.children(NodeId(parent)).filter(|c| d.element(*c).is_some_and(|e| e.is_html("tr"))).map(|c| c.0).collect());
        return Ok(num(index_in(rows, el)));
    }
    // rowIndex: the index in the nearest table's rows collection.
    let table = with_doc(|d| {
        let mut cur = Some(NodeId(parent));
        while let Some(c) = cur {
            if d.element(c).is_some_and(|e| e.is_html("table")) {
                return Some(c.0);
            }
            cur = d.parent(c);
        }
        None
    });
    let Some(t) = table else { return Ok(num(-1.0)) };
    let coll = dom::make_collection(vm, dom::CK_DOCFILTER, t, "rows", "");
    let len = vm.get(coll, &PropertyKey::from_str("length"))?;
    let n = vm.to_number(&len)? as usize;
    for i in 0..n {
        let v = vm.get(coll, &PropertyKey::Index(i as u32))?;
        if dom::node_of(vm, &v) == Some(el) {
            return Ok(num(i as f64));
        }
    }
    Ok(num(-1.0))
}

fn cell_index(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let Some(parent) = dom::parent_of(el) else { return Ok(num(-1.0)) };
    let cells: Vec<usize> = with_doc(|d| d.children(NodeId(parent)).filter(|c| d.element(*c).is_some_and(|e| e.is_html("td") || e.is_html("th"))).map(|c| c.0).collect());
    Ok(num(index_in(cells, el)))
}

fn insert_child_tag(vm: &mut Vm, parent: usize, tag: &str, kids: Vec<usize>, index: i32) -> JsResult<Value> {
    if index < -1 || index > kids.len() as i32 {
        return throw_dom(vm, "IndexSizeError", &format!("The index provided ({index}) is outside the range [-1, {}].", kids.len()));
    }
    let new = dom::create_element(dom::node_document(parent), Namespace::Html, tag);
    let reference = if index == -1 || index as usize == kids.len() { None } else { Some(kids[index as usize]) };
    let p = match reference {
        Some(r) => dom::parent_of(r).unwrap_or(parent),
        None => parent,
    };
    dom::insert(vm, new, p, reference);
    Ok(wrap(vm, new))
}

fn insert_row(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let i = arg(vm, ctx, 0);
    let index = if i.is_undefined() { -1 } else { vm.to_int32(&i)? };
    let is_table = with_doc(|d| dom::is_html_tag(d, el, "table"));
    if is_table {
        let coll = dom::make_collection(vm, dom::CK_DOCFILTER, el, "rows", "");
        let lv = vm.get(coll, &PropertyKey::from_str("length"))?;
        let len = vm.to_number(&lv)? as usize;
        let mut rows = Vec::new();
        for k in 0..len {
            let v = vm.get(coll, &PropertyKey::Index(k as u32))?;
            if let Some(n) = dom::node_of(vm, &v) {
                rows.push(n);
            }
        }
        if rows.is_empty() && (index == -1 || index == 0) {
            // A new row goes into the last tbody, or a new tbody.
            let tbody = with_doc(|d| d.children(NodeId(el)).filter(|c| d.element(*c).is_some_and(|e| e.is_html("tbody"))).last().map(|c| c.0));
            let tb = match tbody {
                Some(t) => t,
                None => {
                    let t = dom::create_element(dom::node_document(el), Namespace::Html, "tbody");
                    dom::insert(vm, t, el, None);
                    t
                }
            };
            return insert_child_tag(vm, tb, "tr", Vec::new(), -1);
        }
        return insert_child_tag(vm, el, "tr", rows, index);
    }
    let rows: Vec<usize> = with_doc(|d| d.children(NodeId(el)).filter(|c| d.element(*c).is_some_and(|e| e.is_html("tr"))).map(|c| c.0).collect());
    insert_child_tag(vm, el, "tr", rows, index)
}

fn insert_cell(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let i = arg(vm, ctx, 0);
    let index = if i.is_undefined() { -1 } else { vm.to_int32(&i)? };
    let cells: Vec<usize> = with_doc(|d| d.children(NodeId(el)).filter(|c| d.element(*c).is_some_and(|e| e.is_html("td") || e.is_html("th"))).map(|c| c.0).collect());
    insert_child_tag(vm, el, "td", cells, index)
}

fn delete_child_at(vm: &mut Vm, ctx: &CallCtx, tags: &[&str]) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let index = vm.to_int32(&arg(vm, ctx, 0))?;
    let kids: Vec<usize> = with_doc(|d| d.children(NodeId(el)).filter(|c| d.element(*c).is_some_and(|e| tags.iter().any(|t| e.is_html(t)))).map(|c| c.0).collect());
    let i = if index == -1 { kids.len() as i32 - 1 } else { index };
    if i < 0 || i as usize >= kids.len() {
        if index == -1 {
            return Ok(Value::Undefined);
        }
        return throw_dom(vm, "IndexSizeError", &format!("The index provided ({index}) is outside the range."));
    }
    dom::remove(vm, kids[i as usize]);
    Ok(Value::Undefined)
}

fn delete_row(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    delete_child_at(vm, ctx, &["tr"])
}

fn delete_cell(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    delete_child_at(vm, ctx, &["td", "th"])
}

fn template_content(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let t = with_doc(|d| d.element(NodeId(el)).and_then(|e| e.template_contents).map(|t| t.0));
    Ok(dom::wrap_opt(vm, t))
}

fn img_complete(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    Ok(Value::Bool(!img_selected_url(el).is_some_and(|u| crate::images::pending(&u) || img_lazy_unrequested(el, &u)))) // AETHERIMGNATURALSRCSET (SR1222): or a loading=lazy source not yet asked; AETHERIMGCOMPLETEPENDING (SR1220): HTML: false only while the selected source's fetch is in flight
}

fn img_natural(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let which = callee_str(vm, ctx);
    let (src, d) = (img_selected_url(el), crate::images::img_source_density(&dom::node_ref(el), crate::images::SELECTION_VIEWPORT).map_or(1.0, |(_, d)| d)); // AETHERIMGNATURALSRCSET (SR1222): the selected source's image (srcset / sizes / picture); AETHERIMGDENSITYCORRECTED (SR1229): with its pixel density
    let dims = src.and_then(|u| crate::images::get(&u)).map(|i| if d.is_finite() && d > 0.0 { ((i.width() as f32 / d).round() as u32, (i.height() as f32 / d).round() as u32) } else { (i.width(), i.height()) }); // AETHERIMGDENSITYCORRECTED (SR1229): HTML density-corrected natural size
    Ok(num(dims.map(|(w, h)| if which == "w" { w } else { h }).unwrap_or(0) as f64))
}

fn img_current_src(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let src = img_selected_url(el); // AETHERIMGNATURALSRCSET (SR1222): HTML currentSrc: the selected source's absolute url, "" when none
    Ok(s(crate::images::bare(&src.unwrap_or_default())))
}

fn image_ctor(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    if ctx.new_target.is_undefined() {
        return vm.throw_type("Failed to construct 'Image': Please use the 'new' operator");
    }
    let doc = dom::main_doc();
    let el = dom::create_element(doc, Namespace::Html, "img");
    let w = arg(vm, ctx, 0);
    let h = arg(vm, ctx, 1);
    if !w.is_undefined() {
        let n = vm.to_uint32(&w)?;
        set_attr(vm, el, "width", &n.to_string());
    }
    if !h.is_undefined() {
        let n = vm.to_uint32(&h)?;
        set_attr(vm, el, "height", &n.to_string());
    }
    Ok(wrap(vm, el))
}

fn audio_ctor(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    if ctx.new_target.is_undefined() {
        return vm.throw_type("Failed to construct 'Audio': Please use the 'new' operator");
    }
    let el = dom::create_element(dom::main_doc(), Namespace::Html, "audio");
    set_attr(vm, el, "preload", "auto");
    let src = arg(vm, ctx, 0);
    if !src.is_undefined() {
        let v = string(vm, &src)?;
        set_attr(vm, el, "src", &v);
    }
    Ok(wrap(vm, el))
}

fn option_ctor(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    if ctx.new_target.is_undefined() {
        return vm.throw_type("Failed to construct 'Option': Please use the 'new' operator");
    }
    let doc = dom::main_doc();
    let el = dom::create_element(doc, Namespace::Html, "option");
    let text = arg(vm, ctx, 0);
    if !text.is_undefined() {
        let t = string(vm, &text)?;
        if !t.is_empty() {
            let tx = dom::create_text(doc, t);
            dom::with_doc_mut(|d| d.append(NodeId(el), NodeId(tx)));
        }
    }
    let value = arg(vm, ctx, 1);
    if !value.is_undefined() {
        let v = string(vm, &value)?;
        set_attr(vm, el, "value", &v);
    }
    if vm.to_boolean(&arg(vm, ctx, 2)) {
        set_attr(vm, el, "selected", "");
    }
    if vm.to_boolean(&arg(vm, ctx, 3)) {
        page(|p| p.checked.insert(el, true));
    }
    Ok(wrap(vm, el))
}

fn canvas_get_context(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    this_element(vm, ctx)?;
    crate::ledger::record_dom("HTMLCanvasElement.getContext-unsupported");
    Ok(Value::Null)
}

fn canvas_to_data_url(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    this_element(vm, ctx)?;
    Ok(s("data:,"))
}

fn label_control(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let hit = match attr_value(el, "for") {
        Some(id) => with_doc(|d| d.query_first(NodeId(dom::root_of(el)), |d, i| d.element_id(i) == Some(id.as_str())).map(|i| i.0)),
        None => with_doc(|d| {
            d.query_first(NodeId(el), |d, i| d.element(i).is_some_and(|e| e.ns == Namespace::Html && matches!(e.local.as_str(), "input" | "select" | "textarea" | "button" | "meter" | "output" | "progress")))
                .map(|i| i.0)
        }),
    };
    Ok(dom::wrap_opt(vm, hit))
}

fn dialog_show(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    set_attr(vm, el, "open", "");
    Ok(Value::Undefined)
}

fn dialog_close(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    if attr_value(el, "open").is_some() {
        remove_attr(vm, el, "open");
        super::events::fire_simple(vm, super::TargetKey::Node(el), "close", false, false);
    }
    Ok(Value::Undefined)
}

// =================================================================================================
// HTMLMediaElement (HTML §4.8.11) over Aether's media registry
// =================================================================================================

fn media_entry(el: usize) -> Option<crate::media::Element> {
    let node = dom::node_ref(el);
    let find = || crate::media::snapshot().into_iter().find(|e| e.node == node);
    if let Some(e) = find() {
        return Some(e);
    }
    // A script-created element registers when it is in the document (as layout would register it).
    if dom::is_connected(el) {
        let doc = dom::node_ref(dom::main_doc());
        crate::media::scan(&doc, &super::page_url());
        return find();
    }
    None
}

fn media_play(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let pc = vm.intr().promise_ctor;
    let (p, resolve, reject) = js_core::builtins::promise::new_capability(vm, &Value::Object(pc))?;
    // No src and no <source>: the resource selection algorithm waits (networkState NETWORK_EMPTY), and
    // the play promise stays pending until a source appears (HTML §4.8.11.5).
    let has_source = attr_value(el, "src").is_some()
        || with_doc(|d| d.children(NodeId(el)).any(|c| d.element(c).is_some_and(|e| e.is_html("source"))));
    if !has_source {
        return Ok(Value::Object(p));
    }
    match media_entry(el) {
        Some(e) if !matches!(e.state, crate::media::State::Error(_)) => {
            let was_paused = !matches!(e.state, crate::media::State::Playing);
            // AETHERMEDIA2 (SR134): Chromium's autoplay policy — audible play() needs the document's
            // sticky activation; without it the promise rejects and the element shows the play affordance.
            let muted = page(|p| p.media_muted.get(&el).copied()).unwrap_or(e.muted);
            if was_paused && !crate::media::play_allowed(&dom::node_ref(el), muted) {
                let ex = dom_exception(vm, "NotAllowedError", "play() failed because the user didn't interact with the document first.");
                vm.call(&reject, &Value::Undefined, &[ex])?;
                return Ok(Value::Object(p));
            }
            crate::media::play(&dom::node_ref(el));
            if was_paused {
                page(|p| p.tasks.push_back(super::Task::Event(super::TargetKey::Node(el), "play".into(), false)));
            }
            vm.call(&resolve, &Value::Undefined, &[Value::Undefined])?;
        }
        _ => {
            let e = dom_exception(vm, "NotSupportedError", "The element has no supported sources.");
            vm.call(&reject, &Value::Undefined, &[e])?;
        }
    }
    Ok(Value::Object(p))
}

fn media_pause(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    if crate::media::pause(&dom::node_ref(el)) {
        page(|p| p.tasks.push_back(super::Task::Event(super::TargetKey::Node(el), "pause".into(), false)));
    }
    Ok(Value::Undefined)
}

fn media_load(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let _ = media_entry(el);
    Ok(Value::Undefined)
}

fn media_can_play_type(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    this_element(vm, ctx)?;
    need(vm, ctx, 1, "HTMLMediaElement", "canPlayType")?;
    let t = string(vm, &arg(vm, ctx, 0))?;
    // AETHERMEDIA2 (SR134): "probably" only for codecs Stria really decodes; a stand-in codec is "maybe"
    Ok(s(match crate::media::play_support(&t) {
        2 => "probably",
        1 => "maybe",
        _ => "",
    }))
}

fn media_paused(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    Ok(Value::Bool(!matches!(media_entry(el).map(|e| e.state), Some(crate::media::State::Playing))))
}

fn media_ended(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    Ok(Value::Bool(matches!(media_entry(el).map(|e| e.state), Some(crate::media::State::Ended))))
}

fn media_current_time_get(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let _ = media_entry(el);
    Ok(num(crate::media::current_time(&dom::node_ref(el)))) // AETHERMEDIA SR107: the seek target while seeking
}

fn media_current_time_set(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let t = vm.to_number(&arg(vm, ctx, 0))?;
    if !t.is_finite() {
        return vm.throw_type("The provided double value is non-finite.");
    }
    crate::media::seek(&dom::node_ref(el), (t.max(0.0) * 1e9) as u64);
    Ok(Value::Undefined)
}

fn media_duration(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    if let Some(d) = crate::media::mse_duration(&dom::node_ref(el)) {
        return Ok(num(d)); // AETHERMEDIA2 (SR134): the MediaSource's duration (NaN, +Infinity)
    }
    Ok(num(media_entry(el).filter(|e| e.duration_ns > 0).map(|e| e.duration_ns as f64 / 1e9).unwrap_or(f64::NAN)))
}

fn media_ready_state(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let _ = media_entry(el);
    Ok(num(crate::media::ready_state(&dom::node_ref(el)) as f64)) // AETHERMEDIA SR107: media/'s machine
}

fn media_network_state(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let _ = media_entry(el);
    Ok(num(crate::media::network_state(&dom::node_ref(el)) as f64)) // AETHERMEDIA SR107
}

fn media_current_src(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let src = crate::media::source_for(&dom::node_ref(el), &super::page_url()).map(|(u, _)| u).unwrap_or_default();
    Ok(s(&src))
}

fn media_volume_get(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    match media_entry(el) {
        Some(_) => Ok(num(crate::media::volume(&dom::node_ref(el)))),
        None => Ok(num(page(|p| p.media_volume.get(&el).copied()).unwrap_or(1.0))),
    }
}

fn media_volume_set(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let v = vm.to_number(&arg(vm, ctx, 0))?;
    if !(0.0..=1.0).contains(&v) {
        return throw_dom(vm, "IndexSizeError", &format!("The volume provided ({v}) is outside the range [0, 1]."));
    }
    page(|p| p.media_volume.insert(el, v));
    // AETHERMEDIA SR107: a registered element's volume goes to Stria (MediaVolume) and media/ fires volumechange
    let forwarded = media_entry(el).is_some() && crate::media::set_volume(&dom::node_ref(el), v) == Ok(true);
    if !forwarded {
        page(|p| p.tasks.push_back(super::Task::Event(super::TargetKey::Node(el), "volumechange".into(), false)));
    }
    Ok(Value::Undefined)
}

fn media_muted_get(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    Ok(Value::Bool(page(|p| p.media_muted.get(&el).copied()).unwrap_or_else(|| attr_value(el, "muted").is_some())))
}

fn media_muted_set(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let b = vm.to_boolean(&arg(vm, ctx, 0));
    page(|p| p.media_muted.insert(el, b));
    crate::media::set_muted(&dom::node_ref(el), b);
    page(|p| p.tasks.push_back(super::Task::Event(super::TargetKey::Node(el), "volumechange".into(), false)));
    Ok(Value::Undefined)
}

fn media_rate(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    this_element(vm, ctx)?;
    Ok(num(1.0))
}

// AETHERMEDIA (SR107): playbackRate, seeking and error over media/'s element model.
fn media_rate_get(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let _ = media_entry(el);
    Ok(num(crate::media::playback_rate(&dom::node_ref(el))))
}

fn media_rate_set(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let r = vm.to_number(&arg(vm, ctx, 0))?;
    if !r.is_finite() {
        return vm.throw_type("The provided double value is non-finite.");
    }
    // AETHERMEDIA2 (SR134): Chromium's supported range (0, or 1/16..16); Stria plays 0.25..4 with the
    // pitch kept and clamps the rest
    if r != 0.0 && !(0.0625..=16.0).contains(&r) {
        return throw_dom(vm, "NotSupportedError", &format!("The provided playback rate ({r}) is not in the supported playback range."));
    }
    let forwarded = media_entry(el).is_some() && crate::media::set_playback_rate(&dom::node_ref(el), r);
    if !forwarded {
        page(|p| p.tasks.push_back(super::Task::Event(super::TargetKey::Node(el), "ratechange".into(), false)));
    }
    Ok(Value::Undefined)
}

fn media_seeking(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    Ok(Value::Bool(crate::media::seeking(&dom::node_ref(el))))
}

fn media_error(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let code = crate::media::error_code(&dom::node_ref(el));
    if code == 0 {
        return Ok(Value::Null);
    }
    // SR2017: Chromium's words. The player's own name the file and what the system said of it: they are the person's.
    let message = if code == 4 { "MEDIA_ELEMENT_ERROR: Format error" } else { "PIPELINE_ERROR_DECODE" };
    let o = vm.new_plain_object();
    vm.create_data_property(o, PropertyKey::from_str("code"), num(code as f64))?;
    vm.create_data_property(o, PropertyKey::from_str("message"), s(message))?;
    for (k, v) in [("MEDIA_ERR_ABORTED", 1.0), ("MEDIA_ERR_NETWORK", 2.0), ("MEDIA_ERR_DECODE", 3.0), ("MEDIA_ERR_SRC_NOT_SUPPORTED", 4.0)] {
        vm.create_data_property(o, PropertyKey::from_str(k), num(v))?;
    }
    Ok(Value::Object(o))
}

fn video_size(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let el = this_element(vm, ctx)?;
    let which = callee_str(vm, ctx);
    Ok(num(media_entry(el).and_then(|e| e.natural).map(|(w, h)| if which == "w" { w } else { h }).unwrap_or(0) as f64))
}

// =================================================================================================
// Installation
// =================================================================================================

pub fn install(vm: &mut Vm) {
    let element = iface("Element").unwrap();
    let he = interface(vm, "HTMLElement", Some(element), None);
    register_iface("HTMLElement", he);
    let p = he.proto;
    attr(vm, p, "innerText", inner_text_get, Some(inner_text_set));
    attr(vm, p, "outerText", inner_text_get, None);
    op(vm, p, "click", 0, click_op);
    op(vm, p, "focus", 0, focus_op);
    op(vm, p, "blur", 0, blur_op);
    attr(vm, p, "tabIndex", tab_index_get, Some(tab_index_set));
    attr(vm, p, "contentEditable", content_editable_get, Some(content_editable_set));
    attr(vm, p, "isContentEditable", is_content_editable, None);
    attr(vm, p, "draggable", draggable_get, Some(draggable_set));
    attr(vm, p, "spellcheck", spellcheck_get, Some(spellcheck_set));
    attr(vm, p, "translate", translate_get, Some(translate_set));
    attr(vm, p, "dataset", dataset_get, None);
    super::events::install_handlers(vm, p, super::events::GLOBAL_HANDLERS);
    // SVGElement/MathMLElement share focus, dataset and the global handlers.
    let svg = interface(vm, "SVGElement", Some(element), None);
    register_iface("SVGElement", svg);
    attr(vm, svg.proto, "dataset", dataset_get, None);
    super::events::install_handlers(vm, svg.proto, super::events::GLOBAL_HANDLERS);
    let svg_graphics = interface(vm, "SVGGraphicsElement", Some(svg), None);
    register_iface("SVGGraphicsElement", svg_graphics);
    let svgsvg = interface(vm, "SVGSVGElement", Some(svg_graphics), None);
    register_iface("SVGSVGElement", svgsvg); super::svg_dom::install(vm); // AETHERSVGDOMGEOMETRY (SR1297): per-tag interfaces and the SVG DOM members
    let mathml = interface(vm, "MathMLElement", Some(element), None);
    register_iface("MathMLElement", mathml);

    for (name, parent) in ELEMENT_IFACES {
        let pi = iface(parent).unwrap();
        let i = interface(vm, name, Some(pi), None);
        register_iface(name, i);
    }
    for (iname, idl_name, content, k) in REFLECT {
        let i = iface(iname).unwrap();
        attr_with(vm, i.proto, idl_name, reflect_get, Some(reflect_set), s(&format!("{content}|{k}")));
    }

    let ip = iface("HTMLInputElement").unwrap().proto;
    attr(vm, ip, "type", input_type_get, Some(input_type_set));
    attr(vm, ip, "value", input_value_get, Some(input_value_set));
    attr(vm, ip, "checked", checked_get, Some(checked_set));
    attr(vm, ip, "form", form_get, None);
    let tp = iface("HTMLTextAreaElement").unwrap().proto;
    attr(vm, tp, "value", textarea_value_get, Some(textarea_value_set));
    attr(vm, tp, "defaultValue", textarea_default_get, Some(textarea_default_set));
    attr(vm, tp, "form", form_get, None);
    let sp = iface("HTMLSelectElement").unwrap().proto;
    attr(vm, sp, "value", select_value_get, Some(select_value_set));
    attr(vm, sp, "selectedIndex", select_selected_index_get, Some(select_selected_index_set));
    attr(vm, sp, "options", select_options, None);
    attr(vm, sp, "length", select_length, None);
    attr(vm, sp, "type", select_type, None);
    attr(vm, sp, "form", form_get, None);
    let op_ = iface("HTMLOptionElement").unwrap().proto;
    attr(vm, op_, "value", option_value_get, Some(option_value_set));
    attr(vm, op_, "text", option_text_get, Some(option_text_set));
    attr(vm, op_, "label", option_text_get, None);
    attr(vm, op_, "selected", option_selected_get, Some(option_selected_set));
    attr(vm, op_, "form", form_get, None);
    let bp = iface("HTMLButtonElement").unwrap().proto;
    attr(vm, bp, "type", button_type_get, Some(button_type_set));
    attr(vm, bp, "form", form_get, None);
    let fp = iface("HTMLFormElement").unwrap().proto;
    attr(vm, fp, "method", form_method_get, Some(form_method_set));
    attr(vm, fp, "elements", form_elements, None);
    op(vm, fp, "submit", 0, form_submit);
    op(vm, fp, "requestSubmit", 0, form_submit);
    op(vm, fp, "reset", 0, form_reset);
    for name in ["HTMLAnchorElement", "HTMLAreaElement"] {
        let p = iface(name).unwrap().proto;
        for part in ["href", "origin", "protocol", "username", "password", "host", "hostname", "port", "pathname", "search", "hash"] {
            let setter = if part == "origin" { None } else { Some(hyper_set as NativeFn) };
            attr_with(vm, p, part, hyper_get, setter, s(part));
        }
        attr(vm, p, "relList", rel_list_get, None);
        let ts = vm.make_native_with("toString", 0, hyper_get, false, Some(vm.intr().function_proto), vec![s("href")]);
        vm.heap.get_mut(p).props.insert(PropertyKey::from_str("toString"), Prop::data(Value::Object(ts), WEC));
    }
    attr(vm, iface("HTMLAnchorElement").unwrap().proto, "text", anchor_text_get, Some(anchor_text_set));
    attr(vm, iface("HTMLLinkElement").unwrap().proto, "relList", rel_list_get, None);
    let scr = iface("HTMLScriptElement").unwrap().proto;
    attr(vm, scr, "text", script_text_get, Some(script_text_set));
    attr(vm, scr, "async", script_async_get, Some(script_async_set));
    attr(vm, iface("HTMLTemplateElement").unwrap().proto, "content", template_content, None);
    let tbl = iface("HTMLTableElement").unwrap().proto;
    attr_with(vm, tbl, "rows", table_coll, None, s("rows"));
    attr_with(vm, tbl, "tBodies", table_coll, None, s("tbodies"));
    // AETHERWPT2 (SR135): HTML §4.9.1's settable caption / tHead / tFoot and their create / delete methods.
    attr_with(vm, tbl, "caption", table_part, Some(table_part_set), s("caption"));
    attr_with(vm, tbl, "tHead", table_part, Some(table_part_set), s("thead"));
    attr_with(vm, tbl, "tFoot", table_part, Some(table_part_set), s("tfoot"));
    for (name, tag) in [("createCaption", "caption"), ("createTHead", "thead"), ("createTFoot", "tfoot")] {
        op_with(vm, tbl, name, 0, table_create_part, s(tag));
    }
    for (name, tag) in [("deleteCaption", "caption"), ("deleteTHead", "thead"), ("deleteTFoot", "tfoot")] {
        op_with(vm, tbl, name, 0, table_delete_part, s(tag));
    }
    op(vm, tbl, "createTBody", 0, table_create_tbody);
    op(vm, tbl, "insertRow", 0, insert_row);
    op(vm, tbl, "deleteRow", 1, delete_row);
    let sec = iface("HTMLTableSectionElement").unwrap().proto;
    attr_with(vm, sec, "rows", table_coll, None, s("srows"));
    op(vm, sec, "insertRow", 0, insert_row);
    op(vm, sec, "deleteRow", 1, delete_row);
    let tr = iface("HTMLTableRowElement").unwrap().proto;
    attr_with(vm, tr, "cells", table_coll, None, s("cells"));
    attr_with(vm, tr, "rowIndex", row_index, None, s("table"));
    attr_with(vm, tr, "sectionRowIndex", row_index, None, s("section"));
    op(vm, tr, "insertCell", 0, insert_cell);
    op(vm, tr, "deleteCell", 1, delete_cell);
    attr(vm, iface("HTMLTableCellElement").unwrap().proto, "cellIndex", cell_index, None);
    let img = iface("HTMLImageElement").unwrap().proto;
    attr(vm, img, "complete", img_complete, None); img_decode_install(vm);
    attr(vm, img, "currentSrc", img_current_src, None);
    attr_with(vm, img, "naturalWidth", img_natural, None, s("w"));
    attr_with(vm, img, "naturalHeight", img_natural, None, s("h"));
    let canvas = iface("HTMLCanvasElement").unwrap().proto;
    op(vm, canvas, "getContext", 1, canvas_get_context);
    op(vm, canvas, "toDataURL", 0, canvas_to_data_url);
    attr(vm, iface("HTMLLabelElement").unwrap().proto, "control", label_control, None);
    let dlg = iface("HTMLDialogElement").unwrap().proto;
    op(vm, dlg, "show", 0, dialog_show);
    op(vm, dlg, "showModal", 0, dialog_show);
    op(vm, dlg, "close", 0, dialog_close);
    // Named constructors (HTML §4.8.3 Image, §4.10.10 Option, §4.8.11 Audio).
    let fpr = vm.intr().function_proto;
    for (name, f, proto) in [
        ("Image", image_ctor as NativeFn, "HTMLImageElement"),
        ("Option", option_ctor, "HTMLOptionElement"),
        ("Audio", audio_ctor, "HTMLAudioElement"),
    ] {
        let c = vm.make_native_with(name, 0, f, true, Some(fpr), Vec::new());
        let pr = iface(proto).unwrap().proto;
        vm.heap.get_mut(c).props.insert(PropertyKey::from_str("prototype"), Prop::data(Value::Object(pr), 0));
        let g = vm.realm().global;
        vm.heap.get_mut(g).props.insert(PropertyKey::from_str(name), Prop::data(Value::Object(c), WC));
        root(vm, Value::Object(c));
    }

    // HTMLMediaElement
    let mi = iface("HTMLMediaElement").unwrap();
    for (n, v) in [
        ("NETWORK_EMPTY", 0.0),
        ("NETWORK_IDLE", 1.0),
        ("NETWORK_LOADING", 2.0),
        ("NETWORK_NO_SOURCE", 3.0),
        ("HAVE_NOTHING", 0.0),
        ("HAVE_METADATA", 1.0),
        ("HAVE_CURRENT_DATA", 2.0),
        ("HAVE_FUTURE_DATA", 3.0),
        ("HAVE_ENOUGH_DATA", 4.0),
    ] {
        konst(vm, mi, n, v);
    }
    let mp = mi.proto;
    op(vm, mp, "play", 0, media_play);
    op(vm, mp, "pause", 0, media_pause);
    op(vm, mp, "load", 0, media_load);
    op(vm, mp, "canPlayType", 1, media_can_play_type);
    attr(vm, mp, "paused", media_paused, None);
    attr(vm, mp, "ended", media_ended, None);
    attr(vm, mp, "currentTime", media_current_time_get, Some(media_current_time_set));
    attr(vm, mp, "duration", media_duration, None);
    attr(vm, mp, "readyState", media_ready_state, None);
    attr(vm, mp, "networkState", media_network_state, None);
    attr(vm, mp, "currentSrc", media_current_src, None);
    attr(vm, mp, "volume", media_volume_get, Some(media_volume_set));
    attr(vm, mp, "muted", media_muted_get, Some(media_muted_set));
    attr(vm, mp, "seeking", media_seeking, None);
    attr(vm, mp, "error", media_error, None);
    attr(vm, mp, "playbackRate", media_rate_get, Some(media_rate_set));
    attr(vm, mp, "defaultPlaybackRate", media_rate, None);
    let vp = iface("HTMLVideoElement").unwrap().proto;
    attr_with(vm, vp, "videoWidth", video_size, None, s("w"));
    attr_with(vm, vp, "videoHeight", video_size, None, s("h"));

    // DOMStringMap
    let dsm = interface(vm, "DOMStringMap", None, None);
    register_iface("DOMStringMap", dsm);
    let handler = vm.new_plain_object();
    for (name, f, len) in [
        ("get", ds_trap_get as NativeFn, 3),
        ("set", ds_trap_set, 4),
        ("has", ds_trap_has, 2),
        ("deleteProperty", ds_trap_delete, 2),
        ("ownKeys", ds_trap_own_keys, 1),
        ("getOwnPropertyDescriptor", ds_trap_gopd, 2),
        ("defineProperty", ds_trap_define, 3),
    ] {
        let fo = vm.make_native(name, len, f, false);
        vm.heap.get_mut(handler).props.insert(PropertyKey::from_str(name), Prop::data(Value::Object(fo), WEC));
    }
    root(vm, Value::Object(handler));
    DATASET_HANDLER.with(|h| h.set(Some(handler)));
}

// ---- AETHERIMGLOADEVENT (LEDGER SR1217): the img element's `load` / `error` — HTML §4.8.4.3 "update the image data" (named tail block) ----

/// AETHERIMGLOADEVENT (SR1217): HTML §4.8.4.3 "update the image data" for `<img>` `el`, run where its source is set (the
/// `src` setter and setAttribute, the parser, innerHTML): ONE element task, never sync. A data: URL that decodes or an
/// image the store holds queues `load`; an undecodable data: URL, a present but empty / unresolvable `src` or a non-http
/// url the store lacks queues `error`; an http(s) image not yet stored is asked of the one off-thread road
/// (`images::request_lazy`; a `loading=lazy` one waits for the lazy pass) and settles in [`img_fetch_settled`].
pub fn img_update_data(el: usize) {
    if !with_doc(|d| d.element(NodeId(el)).is_some_and(|e| e.is_html("img"))) {
        return;
    }
    let Some(abs) = img_selected_url(el) else {
        if attr_value(el, "src").is_some() {
            img_queue(el, false);
        }
        return;
    };
    let ok = if abs.starts_with("data:") {
        crate::images::get(&abs).is_some()
    } else if crate::images::has(&abs) {
        true
    } else if abs.starts_with("http://") || abs.starts_with("https://") || abs.starts_with("blob:") { crate::images::unfail(&abs); // AETHERIMGLAZYBROKEN (SR1228): a src / srcset / picture mutation decides a new request: the lazy pass asks again
        if !dom::node_ref(el).as_element().is_some_and(|e| crate::images::is_lazy(&e.attributes.borrow())) {
            crate::images::request_lazy(&abs);
        }
        return;
    } else {
        false
    };
    img_queue(el, ok);
}

/// The absolute url of `el`'s selected source (srcset / picture aware: the url layout and the fetch use).
pub(crate) fn img_selected_url(el: usize) -> Option<String> {
    crate::images::img_source(&dom::node_ref(el), crate::images::SELECTION_VIEWPORT).and_then(|s| dom::resolve_url(dom::node_document(el), &s))
}

fn img_queue(el: usize, ok: bool) {
    page(|p| p.tasks.push_back(super::Task::Event(super::TargetKey::Node(el), (if ok { "load" } else { "error" }).into(), false)));
}

/// AETHERIMGLOADEVENT (SR1217): the off-thread road settled `abs` (`images::take_lazy_loaded`): every img whose selected
/// source is `abs` gets its `load` (stored) or `error` (refused, failed, undecodable). Runs only when a fetch settles.
pub fn img_fetch_settled(abs: &str, ok: bool) {
    if !super::PAGE.try_with(|p| p.try_borrow().is_ok_and(|p| p.doc.is_some())).unwrap_or(false) {
        return;
    }
    let imgs: Vec<usize> = with_doc(|d| (0..d.nodes.len()).filter(|&i| d.element(NodeId(i)).is_some_and(|e| e.is_html("img"))).collect());
    for el in imgs {
        if img_selected_url(el).as_deref() == Some(abs) {
            img_queue(el, ok);
        }
    }
}

// ---- AETHERIMGCOMPLETEPENDING (LEDGER SR1220): the img relevant mutations past `src`, and `img.decode()` (named tail block) ----

/// AETHERIMGCOMPLETEPENDING (SR1220): HTML §4.8.4.3 relevant mutations, each through the ONE [`img_update_data`]: an img's
/// `src` set (even to its old value), its `srcset` or `sizes` set, changed or removed; a `<picture>` `<source>`'s `srcset`,
/// `sizes`, `media` or `type` (that picture's imgs).
pub fn img_relevant_mutation(el: usize, local: &str, set: bool) {
    let imgs: Vec<usize> = with_doc(|d| match d.element(NodeId(el)) {
        Some(e) if e.is_html("img") && (local == "src" && set || matches!(local, "srcset" | "sizes" | "crossorigin")) => vec![el],
        Some(e) if e.is_html("source") && matches!(local, "srcset" | "sizes" | "media" | "type") => d.parent(NodeId(el)).filter(|&pa| d.element(pa).is_some_and(|pe| pe.is_html("picture"))).map(|pa| d.children(pa).filter(|c| d.element(*c).is_some_and(|ce| ce.is_html("img"))).map(|c| c.0).collect()).unwrap_or_default(),
        _ => Vec::new(),
    });
    for i in imgs { img_update_data(i); }
}

fn img_decode_install(vm: &mut Vm) {
    if let Err(e) = vm.run_script_str(IMG_DECODE) {
        let m = vm.error_string(&e);
        crate::ledger::record_js(&format!("img-decode-prelude-failed:{}", super::clip(&m, 64)));
    }
}

/// AETHERIMGCOMPLETEPENDING (SR1220): HTML §4.8.4.3 `decode()`, settled by the same load / error path: a complete image
/// resolves (rejects `EncodingError` when broken, naturalWidth 0); a pending one waits for its next `load` / `error`.
const IMG_DECODE: &str = r#"
Object.defineProperty(HTMLImageElement.prototype, 'decode', { writable: true, configurable: true, enumerable: false, value: function decode() {
    var img = this;
    return new Promise(function (res, rej) {
        var fail = function () { rej(new DOMException('The source image cannot be decoded.', 'EncodingError')); };
        if (img.complete) { if (img.naturalWidth > 0) { res(); } else { fail(); } return; }
        var done = function (e) { img.removeEventListener('load', done); img.removeEventListener('error', done); if (e.type === 'load') { res(); } else { fail(); } };
        img.addEventListener('load', done); img.addEventListener('error', done);
    });
} });
"#;

// ---- AETHERIMGNATURALSRCSET (LEDGER SR1222): an unasked loading=lazy img is not complete (named tail block) ----

/// AETHERIMGNATURALSRCSET (SR1222): HTML §4.8.4.3: a `loading=lazy` img whose selected http(s) source the lazy pass has
/// not yet asked (not stored, not in flight) has a current request that is not completely available: the lazy pass's own
/// ask rule (`AetherEngine::lazy_images_pass`). A lazy img whose fetch settled FAILED does not read here: it is broken,
/// so complete (AETHERIMGLAZYBROKEN SR1228: `images::failed`, as layout reads it Failed).
fn img_lazy_unrequested(el: usize, abs: &str) -> bool {
    (abs.starts_with("http://") || abs.starts_with("https://")) && !crate::images::has(abs) && dom::node_ref(el).as_element().is_some_and(|e| crate::images::is_lazy(&e.attributes.borrow())) && !crate::images::failed(abs)
}

// ---- AETHERIMGENVIRONMENTCHANGE (LEDGER SR1246): HTML §4.8.4.3 "react to environment changes" on a zoom or resize (named tail block) ----

thread_local! {
    /// AETHERIMGENVIRONMENTCHANGE (SR1246): the document (a Weak of its arena: held, its address is never reused) and the
    /// selection environment its imgs were last re-selected under.
    static ENV_STAMP: std::cell::RefCell<Option<(std::rc::Weak<std::cell::RefCell<html_core::Document>>, ((f32, f32), f32))>> = const { std::cell::RefCell::new(None) };
    /// AETHERIMGENVIRONMENTCHANGE (SR1246): scans run (the counter tests read).
    static ENV_PASSES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// AETHERIMGENVIRONMENTCHANGE (SR1246): the engine's viewport or device pixel ratio moved (the Resize arm, after its relayout):
/// unless the stamp says this document was already re-selected under this environment, ONE scan of its imgs; an img with a
/// `srcset` or a `<picture>` parent whose WANTED source (`images::img_source_wanted`) is an http(s) url neither stored, in
/// flight nor settled failed is asked of the one off-thread road with what it shows now recorded (`images::record_env_upgrade`:
/// it keeps painting until the new one is stored, and [`img_fetch_settled`] then fires its one `load`). A wanted source of
/// lower density than a stored sibling of its own set is never asked (no downgrade); an art-direction flip keeps showing any
/// stored candidate of the img (`images::img_stored_fallback`); an img showing nothing takes [`img_update_data`]. A
/// `loading=lazy` img is asked only when `near` (the lazy pass's test). Answers how many upgrades were asked.
pub fn img_environment_change(near: &dyn Fn(&crate::dom::NodeRef) -> bool) -> usize {
    let Some(doc) = super::PAGE.try_with(|p| p.try_borrow().ok().and_then(|p| p.doc.as_ref().map(|d| std::rc::Rc::downgrade(&d.doc)))).ok().flatten() else { return 0 };
    let env = crate::images::selection_environment();
    if ENV_STAMP.with(|s| s.borrow().as_ref().is_some_and(|(d, e)| d.ptr_eq(&doc) && *e == env)) {
        return 0;
    }
    ENV_STAMP.with(|s| *s.borrow_mut() = Some((doc, env)));
    ENV_PASSES.with(|n| n.set(n.get() + 1));
    let imgs: Vec<usize> = with_doc(|d| (0..d.nodes.len()).filter(|&i| d.element(NodeId(i)).is_some_and(|e| e.is_html("img"))).collect());
    let base = crate::images::page_base();
    let mut asked = 0;
    for el in imgs {
        let node = dom::node_ref(el);
        if attr_value(el, "srcset").is_none() && !node.parent().and_then(|p| p.as_element()).is_some_and(|p| p.name.local.as_ref() == "picture") {
            continue;
        }
        let Some(want) = crate::images::img_source_wanted(&node) else { continue };
        let abs = crate::images::resolve(&base, &want.0);
        if !(abs.starts_with("http://") || abs.starts_with("https://")) || crate::images::has(&abs) || crate::images::pending(&abs) || crate::images::failed(&abs) {
            continue;
        }
        let shown = match crate::images::img_source_density(&node, crate::images::SELECTION_VIEWPORT) {
            Some(s) if s.0 != want.0 => {
                if want.1 <= s.1 {
                    continue; // the larger decoded candidate stays (a narrower window or a lower zoom never downgrades)
                }
                s
            }
            _ => match crate::images::img_stored_fallback(&node) {
                Some(f) => f,
                None => {
                    img_update_data(el);
                    continue;
                }
            },
        };
        if node.as_element().is_some_and(|e| crate::images::is_lazy(&e.attributes.borrow())) && !near(&node) {
            continue;
        }
        crate::images::record_env_upgrade(&abs, shown);
        crate::images::unfail(&abs);
        crate::images::request_lazy(&abs);
        asked += 1;
    }
    asked
}

/// AETHERIMGENVIRONMENTCHANGE (SR1246): how many environment scans this thread ran.
pub fn img_environment_passes() -> usize {
    ENV_PASSES.with(|n| n.get())
}

// ---- AETHERTEXTCHANGEFOCUSSYNC (LEDGER SR1261): the ONE owner of the focus update steps, with a text control's change commit (named tail block) ----

/// AETHERTEXTCHANGEFOCUSSYNC (SR1261): HTML §6.6.4 "focus update steps" for every road (script `focus()` / `blur()`,
/// the engine's click / Tab / autofocus `set_focus`): the old element commits its `change` (§4.10.5.5), then hears
/// blur / focusout naming the new one; the new one hears focus / focusin naming the old one, and a text control
/// takes its value as the commit baseline. A listener that moves focus again (or removes the target) wins: the
/// remaining steps of this move are dropped, so no event fires twice. Returns whether `page.focused` moved.
pub(crate) fn focus_update(vm: &mut Vm, new: Option<usize>) -> bool {
    let old = page(|p| p.focused);
    if old == new {
        return false;
    }
    if let Some(o) = old {
        commit_change(vm, o);
        if page(|p| p.focused) != Some(o) {
            return true; // a change listener moved focus: its move stands
        }
        page(|p| {
            p.focused = None; p.picked_over = None;
            p.change_base = None;
        });
        let quiet = super::window::frames::hears_no_focus(o); if !quiet { super::events::fire_focus(vm, o, "blur", new); } // SR1744: an iframe hears nothing, its window does
        let shifted = page(|p| p.focused).is_some(); // a blur listener moved focus: focusout still fires, naming no target (Blink)
        if !quiet { super::events::fire_focus(vm, o, "focusout", new.filter(|_| !shifted)); }
        if shifted || page(|p| p.focused).is_some() {
            return true; // the listener's move stands; this one is dropped
        }
    }
    let new = new.filter(|&n| dom::is_connected(n)); super::window::frames::focus_moves(vm, new); let Some(n) = new else { return true };
    let el = dom::node_ref(n);
    let base = crate::forms::is_text_editable(&el).then(|| crate::forms::control_value(&el));
    page(|p| {
        p.focused = Some(n);
        p.change_base = base.map(|v| (n, v.clone(), v));
    });
    if super::window::frames::hears_no_focus(n) { super::window::frames::element_hears(vm, n); return true; } super::events::fire_focus(vm, n, "focus", old);
    if page(|p| p.focused) == Some(n) {
        super::events::fire_focus(vm, n, "focusin", old);
    }
    true
}

/// AETHERTEXTCHANGEFOCUSSYNC (SR1261): the commit of a focused text control (blur, Enter): one `change` (bubbles, not
/// cancelable) when the USER's last write is the value and it differs from the value at focus / the last change; a
/// script `value =` (the value is no longer the user's) and an edit back to the baseline fire none. The baseline moves
/// to the value either way.
pub(crate) fn commit_change(vm: &mut Vm, el: usize) {
    let cur = crate::forms::control_value(&dom::node_ref(el));
    let fire = page(|p| match p.change_base.as_mut() {
        Some(b) if b.0 == el => {
            let fire = cur == b.2 && cur != b.1;
            b.1 = cur.clone();
            b.2 = cur.clone();
            fire
        }
        _ => false,
    });
    if fire {
        super::events::fire_simple(vm, super::TargetKey::Node(el), "change", true, false);
    }
}

// ---- AETHERTEXTINDENTFIRSTLINE (LEDGER SR1282): innerText applies text-transform (named tail block) ----

/// AETHERTEXTINDENTFIRSTLINE (SR1282): HTML's "rendered text" of a text node under element `parent`, its computed
/// `text-transform` applied (css-text-3 §2.1, as browsers' innerText does): uppercase, lowercase, or capitalize (each
/// letter after whitespace or at the run's start; the whitespace itself is kept for the innerText collapse).
fn inner_text_transform(parent: NodeId, s: String) -> String {
    match super::cssom::computed_value(parent.0, "text-transform").as_str() {
        "uppercase" => s.to_uppercase(),
        "lowercase" => s.to_lowercase(),
        "capitalize" => {
            let mut out = String::with_capacity(s.len());
            let mut start = true;
            for ch in s.chars() {
                if start && ch.is_alphanumeric() { out.extend(ch.to_uppercase()); } else { out.push(ch); }
                start = ch.is_whitespace();
            }
            out
        }
        _ => s,
    }
}

// ---- AETHERSELECTCONTROLSTATES (LEDGER SR1280): select picks restyle their options; the native select's arrow keys (named tail block) ----

/// AETHERSELECTCONTROLSTATES (SR1280): records a selectedness change of `sel` and each of its options at the current DOM version
/// (the caller has `touch`ed), so the scoped restyle re-matches `option:checked` on every option.
pub(crate) fn note_select_options(sel: usize) {
    let v = page(|p| p.version);
    for el in std::iter::once(sel).chain(options_of(sel)) {
        crate::css::note_change(v, crate::css::Change::Attribute { el, name: "selected".into(), old: None, new: None });
    }
}

/// AETHERSELECTCONTROLSTATES (SR1280): a form state change no attribute carries (`indeterminate =`): counts it in the DOM version
/// and records it, so the restyle sees it (css/mod.rs `restyle_plan`'s `:indeterminate` arm).
pub(crate) fn note_form_state(el: usize, name: &str) {
    super::touch();
    crate::css::note_change(page(|p| p.version), crate::css::Change::Attribute { el, name: name.into(), old: None, new: None });
}

/// AETHERSELECTCONTROLSTATES (SR1280): an arrow key on a focused single `<select>` (Chromium's closed menulist on Linux /
/// Windows): `dir` 1 the next, -1 the previous, `i32::MIN` the first, `i32::MAX` the last ENABLED option (a `disabled`
/// option or one in a disabled optgroup is skipped). The pick becomes the one selected option and fires `input` then
/// `change` (both bubble). At an end nothing changes. False (the key is not the select's) for a multiple or disabled select.
pub(crate) fn select_key_pick(vm: &mut Vm, sel: usize, dir: i32) -> bool {
    if attr_value(sel, "multiple").is_some() || super::controls::disabled(sel) {
        return false;
    }
    let (opts, cur) = with_doc(|d| (super::controls::list_of_options_in(d, sel), super::controls::selected_options_in(d, sel).first().copied()));
    let enabled = |o: &&usize| !with_doc(|d| d.element(NodeId(**o)).is_some_and(|e| e.attr("disabled").is_some()) || d.parent_element(NodeId(**o)).and_then(|g| d.element(g)).is_some_and(|g| g.is_html("optgroup") && g.attr("disabled").is_some()));
    let at = cur.and_then(|c| opts.iter().position(|&o| o == c));
    let to = match (dir, at) {
        (i32::MIN, _) | (1, None) => opts.iter().find(enabled),
        (i32::MAX, _) => opts.iter().rev().find(enabled),
        (1, Some(i)) => opts[i + 1..].iter().find(enabled),
        (-1, Some(i)) => opts[..i].iter().rev().find(enabled),
        _ => None,
    };
    let Some(t) = to.copied().filter(|t| Some(*t) != cur) else { return true };
    for &o in &opts {
        page(|p| p.checked.insert(o, o == t));
    }
    super::touch();
    note_select_options(sel);
    super::events::fire_simple(vm, super::TargetKey::Node(sel), "input", true, false);
    super::events::fire_simple(vm, super::TargetKey::Node(sel), "change", true, false);
    true
}
