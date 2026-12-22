//! CHARTER: Aether (CODEX §2 Web) — the SVG DOM of an inline `<svg>`: the per-tag interfaces, the geometry methods read from
//! the painter's own usvg tree (`render::svg_geometry`), the animated-value reflectors, and the hit descent into the svg
//! that real pointer input and `elementFromPoint` share (AETHERSVGDOMGEOMETRY, LEDGER SR1297).

use super::dom::{self, iface, register_iface};
use super::idl::*;
use js_core::vm::*;

/// AETHERSVGDOMGEOMETRY (SR1297): (tag, interface, parent interface) in Chromium 158's chain; registered after
/// SVGGraphicsElement (html.rs), parents before children.
const IFACES: [(&str, &str, &str); 17] = [
    ("", "SVGGeometryElement", "SVGGraphicsElement"),
    ("", "SVGTextContentElement", "SVGGraphicsElement"),
    ("", "SVGTextPositioningElement", "SVGTextContentElement"),
    ("text", "SVGTextElement", "SVGTextPositioningElement"),
    ("g", "SVGGElement", "SVGGraphicsElement"),
    ("defs", "SVGDefsElement", "SVGGraphicsElement"),
    ("use", "SVGUseElement", "SVGGraphicsElement"),
    ("image", "SVGImageElement", "SVGGraphicsElement"),
    ("symbol", "SVGSymbolElement", "SVGGraphicsElement"),
    ("rect", "SVGRectElement", "SVGGeometryElement"),
    ("circle", "SVGCircleElement", "SVGGeometryElement"),
    ("ellipse", "SVGEllipseElement", "SVGGeometryElement"),
    ("line", "SVGLineElement", "SVGGeometryElement"),
    ("polyline", "SVGPolylineElement", "SVGGeometryElement"),
    ("polygon", "SVGPolygonElement", "SVGGeometryElement"),
    ("path", "SVGPathElement", "SVGGeometryElement"),
    ("svg", "SVGSVGElement", ""),
];

/// AETHERSVGDOMGEOMETRY (SR1297): the interface name of an SVG-namespace element `local` (dom.rs's class name): its own, else
/// SVGElement.
pub(crate) fn iface_for_tag(local: &str) -> &'static str {
    IFACES.iter().find(|(t, ..)| *t == local).map_or("SVGElement", |e| e.1)
}

/// AETHERSVGDOMGEOMETRY (SR1297): the per-tag interfaces, the `__svg_geom` native and the prelude that installs the members
/// (run once per realm from html.rs, after SVGSVGElement).
pub fn install(vm: &mut Vm) {
    for &(_, name, parent) in IFACES.iter().filter(|e| !e.2.is_empty()) {
        let i = interface(vm, name, iface(parent), None);
        register_iface(name, i);
    }
    let g = vm.realm().global;
    let f = vm.make_native("__svg_geom", 4, geom_native, false);
    vm.heap.get_mut(g).props.insert(PropertyKey::from_str("__svg_geom"), Prop::data(Value::Object(f), WC));
    if let Err(e) = vm.run_script_str(PRELUDE) {
        let m = vm.error_string(&e);
        crate::ledger::record_js(&format!("svg-dom-prelude-failed:{}", super::clip(&m, 64)));
    }
}

/// AETHERSVGDOMGEOMETRY (SR1297): `__svg_geom(el, op, x, y)`: `render::svg_geometry`'s numbers for `op` (`bbox`, `abox`,
/// `ctm`, `path`, `fill`, `stroke`), or `origin` (the outer svg's content-box origin in client px); null when there are none.
fn geom_native(vm: &mut Vm, ctx: &CallCtx) -> JsResult<Value> {
    let (a0, a1, a2, a3) = (arg(vm, ctx, 0), arg(vm, ctx, 1), arg(vm, ctx, 2), arg(vm, ctx, 3));
    let Some(el) = dom::node_of(vm, &a0) else { return Ok(Value::Null) };
    let op = vm.to_string(&a1)?.to_rust();
    let (x, y) = (vm.to_number(&a2)? as f32, vm.to_number(&a3)? as f32);
    let n = dom::node_ref(el);
    let v = if op == "origin" {
        crate::render::svg_outer(&n).and_then(|s| super::cssom::svg_content_box(s.id().0)).map(|b| vec![b.0, b.1])
    } else {
        crate::render::svg_geometry(&n, &op, x, y)
    };
    Ok(match v {
        Some(v) => {
            let vals = v.into_iter().map(num).collect();
            Value::Object(vm.new_array(vals))
        }
        None => Value::Null,
    })
}

/// AETHERSVGDOMGEOMETRY (SR1297): hit element `n` (an outer svg's box) continued into the svg: the shape under viewport point
/// (`x`, `y`) that is a hit target (`cssom::hit_excluded`), else `n` itself (lib.rs `hit_test_at`'s answer).
pub(crate) fn hit_into(n: crate::dom::NodeRef, x: f64, y: f64) -> crate::dom::NodeRef {
    shape_at(&n, x, y).unwrap_or(n)
}

/// AETHERSVGDOMGEOMETRY (SR1297): `elementsFromPoint`'s list with the shape under the point first when the topmost hit is an
/// outer svg (Chromium 158 lists the shape, then the svg: no `<g>`).
pub(crate) fn hits_into(mut out: Vec<usize>, x: f64, y: f64) -> Vec<usize> {
    if let Some(s) = out.first().and_then(|&f| shape_at(&dom::node_ref(f), x, y)) {
        out.insert(0, s.id().0);
    }
    out
}

/// SR1297: the shape of outer svg `n` under viewport point (`x`, `y`) (`render::svg_hit` in content-box px).
fn shape_at(n: &crate::dom::NodeRef, x: f64, y: f64) -> Option<crate::dom::NodeRef> {
    if !super::cssom::svg_in_page(n) || crate::render::svg_outer(n).is_none_or(|o| o.id() != n.id()) {
        return None;
    }
    let (ox, oy, _, _) = super::cssom::svg_content_box(n.id().0)?;
    crate::render::svg_hit(n, (x - ox) as f32, (y - oy) as f32, &|m| !super::cssom::hit_excluded(m.id().0))
}

/// AETHERSVGDOMGEOMETRY (SR1297): the members, over `__svg_geom` and the attributes. Matrices are the canvas prelude's
/// DOMMatrix, boxes DOMRect. SVGPoint is a plain class here (no DOMPoint). The reflectors are live objects over the attribute
/// (a `.value` write sets it); list writes and % / em lengths are owed (AETHER-SVG-DOM-TRANSFORM-LIST-WRITE).
const PRELUDE: &str = r##"
(function () {
    var G = globalThis.__svg_geom;
    delete globalThis.__svg_geom;
    var def = function (P, n, f) { Object.defineProperty(P, n, { value: f, writable: true, enumerable: true, configurable: true }); };
    var get = function (P, n, g) { Object.defineProperty(P, n, { get: g, enumerable: true, configurable: true }); };
    var E = SVGElement.prototype, GR = SVGGraphicsElement.prototype, GE = SVGGeometryElement.prototype, S = SVGSVGElement.prototype;
    var M = function (a) { return new DOMMatrix(a || [1, 0, 0, 1, 0, 0]); };
    function SVGPoint(x, y) { this.x = x || 0; this.y = y || 0; }
    def(SVGPoint.prototype, 'matrixTransform', function (m) { return new SVGPoint(m.a * this.x + m.c * this.y + m.e, m.b * this.x + m.d * this.y + m.f); });
    Object.defineProperty(SVGPoint.prototype, Symbol.toStringTag, { value: 'SVGPoint' });
    var owner = function (e) { for (var p = e.parentNode; p && p.nodeType === 1; p = p.parentNode) if (p instanceof SVGSVGElement) return p; return null; };
    get(E, 'ownerSVGElement', function () { return owner(this); });
    get(E, 'viewportElement', function () { return owner(this); });
    var TY = { matrix: 1, translate: 2, scale: 3, rotate: 4, skewX: 5, skewY: 6 };
    var list = function (s) {
        var out = [];
        String(s || '').replace(/(matrix|translate|scale|rotate|skewX|skewY)\s*\(([^)]*)\)/g, function (_, f, a) {
            var v = a.trim().split(/[\s,]+/).map(Number), r = v[0] || 0, m = M();
            if (f === 'matrix') m = M(v.slice(0, 6));
            else if (f === 'translate') m = m.translate(r, v[1] || 0);
            else if (f === 'scale') m = m.scale(r, v.length > 1 ? v[1] : r);
            else if (f === 'rotate') m = v.length > 2 ? m.translate(v[1], v[2]).rotate(r).translate(-v[1], -v[2]) : m.rotate(r);
            else m = f === 'skewX' ? m.skewX(r) : m.skewY(r);
            out.push({ type: TY[f], matrix: m, angle: f === 'rotate' || f.indexOf('skew') === 0 ? r : 0 });
        });
        return out;
    };
    var own = function (e) { return list(e.getAttribute('transform')).reduce(function (a, t) { return a.multiply(t.matrix); }, M()); };
    def(GR, 'getBBox', function () { var b = G(this, 'bbox') || [0, 0, 0, 0]; return new DOMRect(b[0], b[1], b[2], b[3]); });
    def(GR, 'getCTM', function () {
        var m = G(this, 'ctm');
        if (m) return M(m);
        var p = this.parentNode;
        return p && p.getCTM ? p.getCTM().multiply(own(this)) : M();
    });
    def(GR, 'getScreenCTM', function () { var o = G(this, 'origin'); return o ? M([1, 0, 0, 1, o[0], o[1]]).multiply(this.getCTM()) : null; });
    def(GR, 'getBoundingClientRect', function () {
        if (!owner(this)) return Element.prototype.getBoundingClientRect.call(this);
        var b = G(this, 'abox'), o = G(this, 'origin');
        return b && o ? new DOMRect(b[0] + o[0], b[1] + o[1], b[2], b[3]) : new DOMRect(0, 0, 0, 0);
    });
    def(GR, 'getClientRects', function () { return owner(this) ? [this.getBoundingClientRect()] : Element.prototype.getClientRects.call(this); });
    def(GE, 'isPointInFill', function (p) { var r = G(this, 'fill', p.x, p.y); return !!(r && r[0]); });
    def(GE, 'isPointInStroke', function (p) { var r = G(this, 'stroke', p.x, p.y); return !!(r && r[0]); });
    var walk = function (e, stop) {
        var a = G(e, 'path') || [], t = 0, px, py, first = true;
        for (var i = 0; i < a.length; i += 2) {
            var x = a[i], y = a[i + 1];
            if (x !== x) { px = undefined; continue; }
            if (px === undefined) { if (first && stop === 0) return [x, y]; first = false; px = x; py = y; continue; }
            var d = Math.hypot(x - px, y - py);
            if (stop !== undefined && t + d >= stop) { var k = d ? (stop - t) / d : 0; return [px + (x - px) * k, py + (y - py) * k]; }
            t += d; px = x; py = y;
        }
        return stop === undefined ? t : [px || 0, py || 0];
    };
    def(GE, 'getTotalLength', function () { return walk(this); });
    def(GE, 'getPointAtLength', function (l) { var q = walk(this, Math.max(0, +l || 0)); return new SVGPoint(q[0], q[1]); });
    def(S, 'createSVGPoint', function () { return new SVGPoint(); });
    def(S, 'createSVGMatrix', function () { return M(); });
    var anim = function (b) { return { baseVal: b, animVal: b }; };
    var LEN = { SVGSVGElement: 'x y width height', SVGRectElement: 'x y width height rx ry', SVGImageElement: 'x y width height', SVGUseElement: 'x y width height', SVGCircleElement: 'cx cy r', SVGEllipseElement: 'cx cy rx ry', SVGLineElement: 'x1 y1 x2 y2' };
    Object.keys(LEN).forEach(function (I) {
        LEN[I].split(' ').forEach(function (a) {
            get(globalThis[I].prototype, a, function () {
                var e = this, v = {};
                Object.defineProperty(v, 'value', { get: function () { return parseFloat(e.getAttribute(a)) || 0; }, set: function (x) { e.setAttribute(a, String(x)); }, enumerable: true });
                Object.defineProperty(v, 'valueAsString', { get: function () { return e.getAttribute(a) || '0'; }, enumerable: true });
                return anim(v);
            });
        });
    });
    get(S, 'viewBox', function () {
        var e = this, v = {};
        ['x', 'y', 'width', 'height'].forEach(function (k, i) { get(v, k, function () { return +String(e.getAttribute('viewBox') || '').trim().split(/[\s,]+/)[i] || 0; }); });
        return anim(v);
    });
    get(GR, 'transform', function () {
        var e = this, items = function () { return list(e.getAttribute('transform')); };
        var l = {
            getItem: function (i) { var t = items()[i]; if (!t) throw new DOMException("Failed to execute 'getItem' on 'SVGTransformList': The index provided (" + i + ') is greater than or equal to the maximum bound (' + items().length + ').', 'IndexSizeError'); return t; },
            consolidate: function () { return items().length ? { type: 1, matrix: own(e), angle: 0 } : null; }
        };
        get(l, 'numberOfItems', function () { return items().length; });
        get(l, 'length', function () { return items().length; });
        return anim(l);
    });
    get(E, 'className', function () {
        var e = this, v = {};
        Object.defineProperty(v, 'baseVal', { get: function () { return e.getAttribute('class') || ''; }, set: function (x) { e.setAttribute('class', String(x)); }, enumerable: true });
        get(v, 'animVal', function () { return e.getAttribute('class') || ''; });
        return v;
    });
    [SVGUseElement, SVGImageElement].forEach(function (I) {
        get(I.prototype, 'href', function () { var e = this, v = {}; ['baseVal', 'animVal'].forEach(function (k) { get(v, k, function () { return e.getAttribute('href') || e.getAttributeNS('http://www.w3.org/1999/xlink', 'href') || ''; }); }); return v; });
    });
})();
"##;
