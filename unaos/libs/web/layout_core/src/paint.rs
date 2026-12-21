//! The paint half of a box's style: what the cascade specified for paint (and the few layout facts the
//! builder's tag defaults and the cascade hand to the later passes), keyed by box in `LayoutTree::paint_map`.
//! Moved verbatim from handlers/aether/src/layout/mod.rs; the gradient and shadow value types are the host's
//! ([`Host::Gradient`], [`Host::Shadow`]), so the host's renderer reads the same fields it always did.

use crate::prelude::*;
use crate::Host;

/// Specified paint properties for one box. `None` = not specified here;
/// color and font-size inherit down the tree at render time.
#[derive(Debug, Clone)]
pub struct PaintStyle<H: Host> {
    pub background: Option<(u8, u8, u8)>,
    pub color: Option<(u8, u8, u8)>,
    /// AETHERCSSCOLORALPHAZEROONEROAD (SR1126): the alpha of `color` (css-color-4 §4: one <color>; None = opaque, `transparent` = Some(0.0)); moves with `color`.
    pub color_alpha: Option<f32>,
    pub font_size: Option<f32>,
    /// font-weight (css-fonts-4 §2.2): absolute, or relative to the parent's.
    pub weight: Option<FontWeight>,
    /// Per-side borders [top, right, bottom, left]: (width px, color).
    /// None side = no stroke. Whole-Option None = unspecified.
    pub border: Option<[Option<(f32, (u8, u8, u8))>; 4]>,
    /// Resolved line height: multiplier of font size (px values are
    /// converted at parse time against the 16px base — approximation).
    pub line_height: Option<f32>,
    /// background-image url (as written; resolved via images::get at paint).
    pub bg_image: Option<String>,
    /// AETHERCSSWIDEBACKGROUNDIMAGENONE (SR1015): this block declared `background-image: none` (`merge_paint` clears the earlier image and gradient).
    pub bg_image_none: bool,
    /// AETHERCSSBACKGROUNDMULTILAYER (SR1052): background layers 2..n of a comma list in list order (the first layer is `bg_image` / `bg_gradient`; None = unspecified, Some = this block declared the list).
    pub bg_more: Option<Vec<BgLayer<H>>>,
    /// visibility:hidden / opacity:0 — box keeps its space, paints nothing.
    pub hidden: Option<bool>,
    /// overflow != visible — descendants clip to this box's rect.
    pub clip: Option<bool>,
    /// text-decoration underline on/off (None = tag default).
    pub underline: Option<bool>,
    /// white-space:nowrap — text measures and draws on one line.
    pub nowrap: Option<bool>,
    /// font-family: an interned family-list id (`fonts::family_list`; 0 sans-serif, 1 serif,
    /// 2 monospace, 3 the standard font).
    pub family: Option<u16>,
    /// Font style: 0 = normal, 1 = italic.
    pub italic: Option<bool>,
    /// Text transform: 0 = none, 1 = uppercase, 2 = lowercase, 3 = capitalize.
    pub text_transform: Option<u8>,
    /// border-top-width, border-right-width, border-bottom-width, border-left-width.
    /// Overrides border[side].0 if set. AETHERCSSBORDERSIDESTYLEWIDTH (SR1069): the ONE per-side width store (`border-width`, the longhands and the shorthands' width write it; a style-created side takes it, else medium).
    pub border_width: Option<[Option<f32>; 4]>,
    /// background-size: (width, height) in pixels or as fractional shorthand values.
    /// Empty string means default (cover), other values stored as-is for rendering.
    pub bg_size: Option<String>, pub bg_size_more: Option<Vec<String>>,
    /// background-position: stored as-is for rendering (e.g., "center", "50% 50%").
    pub bg_position: Option<String>, pub bg_position_more: Option<Vec<String>>,
    /// background-repeat: 0 = repeat, 1 = no-repeat, 2 = repeat-x, 3 = repeat-y.
    pub bg_repeat: Option<u8>, pub bg_repeat_more: Option<Vec<u8>>,
    /// The image-replacement idiom (text-indent:-9999px): the fallback TEXT
    /// is hidden, but the box and its background image still paint.
    pub text_hidden: Option<bool>, pub text_indent: Option<(f32, bool, bool)>, pub list_inside: Option<bool>, pub first_line_color: Option<(u8, u8, u8)>, // AETHERTEXTINDENTFIRSTLINE (SR1282): text-indent (value, %, hanging; css::text_indent_of), list-style-position inside, the ::first-line colour (aether generated.rs sets it on the block's box)
    /// mask-image url — an alpha stencil for this box's background paint.
    pub mask_image: Option<String>, pub cursor_urls: Option<Vec<(String, f32, f32)>>, // AETHERCSSIMAGESETCURSOR (SR1259): the cursor url candidates + hotspots (Some(empty) = a keyword-only cursor)
    /// mask-size / mask-position / mask-repeat, same grammar as their
    /// background-* counterparts.
    pub mask_size: Option<String>,
    pub mask_position: Option<String>,
    pub mask_repeat: Option<u8>,
    /// text-align: 0 = left/start, 1 = center, 2 = right/end. INHERITED —
    /// remeasure walks it down the box tree and turns it into the flex
    /// alignment of each descendant's own formatting context.
    pub text_align: Option<u8>, pub text_align_last: Option<u8>, pub text_justify: Option<u8>, // AETHERTEXTJUSTIFY (SR1156): css-text-3 §7.4, 0 auto 1 none 2 inter-word 3 inter-character; INHERITED; AETHERTEXTALIGNLAST (SR1062): css-text-3 §7.2, the text-align codes, 255 auto; INHERITED
    /// object-fit (replaced content: `<video>` frames and posters, see `media::object_fit_rect`):
    /// 0 fill, 1 contain, 2 cover, 3 none, 4 scale-down. None = the element's default
    /// (contain for video).
    pub object_fit: Option<u8>,
    /// object-position, as written.
    pub object_position: Option<String>,
    /// `display: flex` (true) versus a block-ish display (false). A real
    /// flex container's children are flex items: each establishes its own
    /// formatting context, so no margin collapses through them.
    pub flex_container: Option<bool>,
    /// Per-side border-style [top, right, bottom, left]: 0 solid, 1 dashed,
    /// 2 dotted, 3 double (groove/ridge/inset/outset paint solid).
    pub border_style: Option<[u8; 4]>,
    /// border-radius per corner [top-left, top-right, bottom-right,
    /// bottom-left]: px when >= 0, a fraction of the box width when < 0
    /// (-0.5 = 50%).
    pub radius: Option<[f32; 4]>, /** AETHERBORDERRADIUSELLIPTICALPAINT (SR1195): vertical radii, same encoding (a % is of the box height); None = equal to `radius`, px only (css-backgrounds-3 §5.1). */ pub radius_v: Option<[f32; 4]>,
    /// white-space (css-text-3 §3): 0 normal, 1 nowrap, 2 pre, 3 pre-wrap,
    /// 4 pre-line, 5 break-spaces. Inherited.
    pub white_space: Option<u8>,
    /// AETHERCSSOMWHITESPACELONGHANDSWRITE (SR1044): a lone `white-space-collapse` (css-text-4 §4): a representative
    /// white-space code whose collapse half is the value; resolved over the inherited code by `css::white_space_halves`.
    pub ws_collapse: Option<u8>,
    /// AETHERCSSOMWHITESPACELONGHANDSWRITE (SR1044): a lone `text-wrap-mode` / `text-wrap`: a representative code whose
    /// wrap half is the value (the same resolve).
    pub ws_wrap: Option<u8>,
    /// word-break: 0 normal, 1 break-all, 2 keep-all. Inherited.
    pub word_break: Option<u8>,
    /// overflow-wrap: 0 normal, 1 break-word, 2 anywhere (AETHERLINEBREAKFACTS SR1281). Inherited.
    pub overflow_wrap: Option<u8>, pub hyphens: Option<u8>, pub tab_size: Option<f32>, pub line_break: Option<u8>, // AETHERLINEBREAKFACTS (SR1281): hyphens / tab-size / line-break, the TextMode codes; inherited
    /// letter-spacing in px. Inherited.
    pub letter_spacing: Option<f32>,
    /// text-decoration: line-through.
    pub line_through: Option<bool>,
    /// AETHERCSSTEXTDECORATIONOVERLINE (SR1128): text-decoration: overline (the line set's third flag; propagated as line-through).
    pub overline: Option<bool>,
    /// AETHERCSSTEXTDECORATIONCOLOR (SR1018): `text-decoration-color` (css-text-decor-3 §2.3): `Some(Some(c))` a colour,
    /// `Some(None)` `currentcolor` (the initial value; the `text-decoration` shorthand resets to it), None unspecified.
    pub decoration_color: Option<Option<(u8, u8, u8)>>,
    /// AETHERCSSTEXTDECORATIONCOLORALPHA (SR1148): the alpha of a declared `text-decoration-color` (None = opaque or currentcolor, `transparent` = Some(0.0)); moves with `decoration_color`.
    pub deco_alpha: Option<f32>,
    /// AETHERCSSTEXTDECORATIONSTYLETHICKNESS (SR1038): `text-decoration-style` (css-text-decor-3 §2.2): 0 solid 1 double
    /// 2 dotted 3 dashed 4 wavy ([`crate::css::deco_style_code`]); the shorthand resets it to solid; None unspecified.
    pub decoration_style: Option<u8>,
    /// AETHERCSSTEXTDECORATIONSTYLETHICKNESS (SR1038): `text-decoration-thickness` (css-text-decor-4 §3.4) in the
    /// decoration_color marker shape: `Some(Some(px))` a length, `Some(None)` auto / from-font (the face's), None unspecified.
    pub decoration_thickness: Option<Option<f32>>,
    /// AETHERCSSTEXTUNDERLINEOFFSET (SR1045): `text-underline-offset` (css-text-decor-4 §2.6, inherited since SR1116: its explicit inherit is [`INHERIT_UNDERLINE_OFFSET`]) in the same
    /// marker shape: `Some(Some(px))` added to the underline's auto / under position, `Some(None)` auto, None unspecified.
    pub underline_offset: Option<Option<f32>>,
    /// AETHERCSSTEXTUNDERLINEOFFSET (SR1045): `text-underline-position` (css-text-decor-4 §2.5, inherited): 0 auto, 1
    /// from-font, 2 under ([`crate::css::underline_position_code`]); its explicit inherit is [`INHERIT_UNDERLINE_POSITION`].
    pub underline_position: Option<u8>,
    /// On TEXT nodes (set by the inline whitespace pass): a collapsible
    /// space survives before / after this run.
    pub ws_lead: Option<bool>,
    pub ws_trail: Option<bool>,
    /// Author outer display: 0 inline, 1 block-level, 2 inline-level box.
    pub display_kind: Option<u8>,
    /// The UA vertical margin of this element in em of its own font size,
    /// and the px it was built with (against the 16px default): remeasure
    /// rescales an untouched UA margin to the element's real font size.
    pub ua_vmargin: Option<(f32, f32)>,
    /// [width, min-width, max-width] given as a math function mixing % and
    /// lengths (`min(300px, 80%)`), resolved after a first layout against
    /// the containing block's content width. A plain value clears it.
    pub pct_math: Option<[Option<String>; 3]>,
    /// border-collapse: collapse (true) / separate (false). On tables.
    pub border_collapse: Option<bool>,
    /// AETHERCAPTIONSIDECSS (SR462): caption-side: bottom (true) / top (false). INHERITED, resolved where it is read
    /// (tree.rs `caption_side_order`); a caption's align= is written here first, the cascade overlays it.
    pub caption_side: Option<bool>,
    /// border-spacing in px (horizontal = vertical here). On tables.
    pub border_spacing: Option<f32>,
    /// The author gave this box a `width` (any value).
    pub has_width: Option<bool>,
    /// position: 0 static, 1 relative, 2 absolute, 3 fixed, 4 sticky.
    pub position_kind: Option<u8>,
    /// z-index: Some(None) = auto, Some(Some(z)) = an integer.
    pub z_index: Option<Option<i32>>,
    /// display: list-item (true) / any other display (false).
    pub list_item: Option<bool>,
    /// list-style-type: 0 none, 1 disc, 2 circle, 3 square, 4 decimal,
    /// 5 lower-alpha, 6 upper-alpha, 7 lower-roman, 8 upper-roman,
    /// 9 decimal-leading-zero. Inherited.
    pub list_style: Option<u8>, pub list_image: Option<Option<String>>, // AETHERLISTSTYLECONTENTIMAGE (SR1258): list-style-image url (Some(None) = none); inherited through the painter's box road
    /// A linear-gradient background layer (Some(None) = `none` cleared it).
    pub bg_gradient: Option<Option<H::Gradient>>,
    /// Outer box shadows (empty = none).
    pub shadows: Option<Vec<H::Shadow>>,
    /// vertical-align (CSS 2.2 §10.8.1): (kind, value) — 0 baseline, 1 sub,
    /// 2 super, 3 middle, 4 text-top, 5 text-bottom, 6 top, 7 bottom,
    /// 8 a length in px (raise), 9 a percentage of line-height (fraction).
    pub vertical_align: Option<(u8, f32)>,
    /// float: 0 none, 1 left, 2 right, 3 inline-start, 4 inline-end (SR1157: resolved by `css::float_side`).
    pub float: Option<u8>,
    /// AETHERFLOATBFC (SR1292): `display: flow-root` (css-display-3 §2.3): a block box that establishes a block formatting context (`inline::is_bfc_root`).
    pub flow_root: Option<bool>,
    /// opacity in [0, 1] (0 also sets `hidden`).
    pub opacity: Option<f32>, /** AETHERPSEUDOPLACEHOLDERSELECTION (SR1269): `display: contents` (css-display-3 §2.5) was the winning display keyword (Some(false): another keyword won): the element generates no box; the host splices its children into its parent's (handlers/aether layout `contents_children`). */ pub contents: Option<bool>,
    /// table-layout: fixed (true) / auto (false). On tables.
    pub table_fixed: Option<bool>,
    /// Alpha of the background colour (css-color-4; absent = opaque).
    pub bg_alpha: Option<f32>,
    /// Alpha of each side's border colour, [top, right, bottom, left] (absent / a None side = opaque; SR1112: per side).
    pub border_alpha: Option<[Option<f32>; 4]>,
    /// How `font_size` was specified: (0, f) = f x the parent's font-size
    /// (em, %, smaller/larger), (1, f) = f x the root's (rem), (2, _) =
    /// absolute (font_size as is).
    pub font_size_rel: Option<(u8, f32)>,
    /// The element's computed font-size in px, written by remeasure (the
    /// painter reads it instead of re-deriving the em chain).
    pub used_font_size: Option<f32>,
    /// Every length-valued declaration in cascade order (property, value):
    /// remeasure re-applies them against the element's own font when any is
    /// font-relative (em/rem/ex/ch, css-values-4 §6.1).
    pub font_rel: Option<Vec<(String, String)>>,
    /// font-stretch in percent (css-fonts-4 §2.3).
    pub stretch: Option<u16>,
    /// AETHERFONTSYNTHESISPROPERTY (SR750): css-fonts-4 §6 font-synthesis-weight / -style / -small-caps (SR772) / -position (SR1080: nothing paints it), Some(true) = auto.
    pub synth_weight: Option<bool>, pub synth_style: Option<bool>, pub synth_small_caps: Option<bool>, pub synth_position: Option<bool>, pub small_caps: Option<Caps>, pub inherit: u32, pub revert: u32, pub has_height: Option<bool>, // fold seam SR806/SR815
    /// word-spacing in px (css-text-3 §7.1).
    pub word_spacing: Option<f32>,
    /// direction: rtl (true) / ltr (false) (css-writing-modes-4 §2.1; `dir` maps onto it).
    pub rtl: Option<bool>, pub unicode_bidi: Option<u8>,
    /// text-shadow (css-text-decor-3 §4): none = Some(empty).
    pub text_shadows: Option<Vec<H::Shadow>>,
    /// AETHERGEN (SR71): the author-styled `::marker` of a list item (`generated::generate`).
    pub marker: Option<Rc<MarkerPaint>>,
    /// clear (CSS 2.2 §9.5.2): 0 none, 1 left, 2 right, 3 both, 4 inline-start, 5 inline-end (SR1157: `css::clear_side`). Acted on for a generated clearfix
    /// box at the end of an inline formatting context (`generated`, `clear_floats`).
    pub clear: Option<u8>,
    /// AETHERSTYLE2 (SR95): `transform` (css-transforms-1 §5) as its function list; empty = `none`.
    pub transform: Option<Vec<TransformOp>>,
    /// The individual transform properties (css-transforms-2 §5.1): `translate`, `rotate`, `scale`
    /// (`none` = an identity matrix).
    pub tf_translate: Option<TransformOp>,
    pub tf_rotate: Option<TransformOp>,
    pub tf_scale: Option<TransformOp>,
    /// `transform-origin` (css-transforms-1 §6) as [x, y] length-percentages of the border box.
    pub transform_origin: Option<[LenPct; 2]>,
    /// `clip-path` basic shape (css-masking-1 §5.1); Some(None) = `none`.
    pub clip_path: Option<Option<ClipShape>>,
    /// The px insets [top, right, bottom, left] as specified (`top`/`right`/`bottom`/`left`/`inset`;
    /// a percentage or `auto` side is None): a sticky box's constraint rectangle (css-position-3 §3.4),
    /// read by the painter because a sticky box's insets are not folded into taffy.
    pub inset_px: Option<[Option<f32>; 4]>,
    /// AETHERSTYLE3 (SR103): `filter` (Filter Effects 1 §5) as written, validated by svg_core's parser;
    /// Some(None) = `none`. Painted as a group through [`crate::effects::filter_rgba`].
    pub filter: Option<Option<String>>,
    /// `backdrop-filter` (Filter Effects 2 §3) as written; Some(None) = `none`.
    pub backdrop_filter: Option<Option<String>>,
    /// AETHERSTYLE3 (SR103): `overflow-x` / `overflow-y` (css-overflow-3 §3) as [x, y] codes —
    /// [`crate::scroll::VISIBLE`] 0, `HIDDEN` 1, `CLIP` 2, `SCROLL` 3, `AUTO` 4. `clip` above stays the
    /// paint-time "clips its descendants" flag every non-visible value sets.
    pub overflow: Option<[u8; 2]>,
    /// AETHERSTYLE3 (SR103): css-multicol-1 — `column-count` / `column-width` (Some(None) = `auto`), the
    /// multicol gutter in px (`column-gap`; None = `normal`, 1em), `column-fill` (0 balance, 1 auto) and the
    /// `column-rule` longhands (style [`crate::multicol::RULE_NONE`] = none / hidden).
    pub col_count: Option<Option<u32>>,
    pub col_width: Option<Option<f32>>,
    pub col_gap: Option<Option<f32>>, // AETHERCSSALIGNCONTENTFIELD (SR1016): Some(None) = an explicit normal (1em), the col_width shape
    pub col_fill: Option<u8>,
    pub col_rule_width: Option<f32>,
    pub col_rule_style: Option<u8>,
    pub col_rule_color: Option<(u8, u8, u8)>,
    /// AETHERSTYLE3 (SR103): `writing-mode` (css-writing-modes-4 §3.1; [`crate::writing`] codes), inherited.
    pub writing_mode: Option<u8>,
    /// `text-orientation` (§5.1): 0 mixed, 1 upright, 2 sideways. Glyphs paint sideways in every vertical
    /// mode (the `mixed` rendering of Latin); upright CJK is not rotated back.
    pub text_orientation: Option<u8>,
    /// AETHERSTYLE3 (SR103): `container-type` (css-contain-3 §3.1): 0 normal, 1 size, 2 inline-size;
    /// `container-name` (Some(empty) = none); `contain`'s size containment (0 none, 1 size, 2 inline-size).
    pub container_type: Option<u8>,
    pub container_name: Option<Vec<String>>,
    pub contain_size: Option<u8>,
    /// AETHERSTYLE3B (SR115): `scrollbar-gutter` (css-overflow-3 §6.1): 0 auto (overlay bars), 1 stable, 2
    /// stable both-edges — a scroll container reserves [`crate::scroll::SCROLLBAR`] px of layout space.
    pub scrollbar_gutter: Option<u8>,
    /// `scroll-behavior` (CSSOM View §5.1): true = smooth (programmatic scrolls animate).
    pub scroll_smooth: Option<bool>,
    /// `scroll-snap-type` (css-scroll-snap-1 §5.1): (axes: 0 none, 1 x, 2 y, 3 both; 1 = mandatory, 0 =
    /// proximity).
    pub snap_type: Option<(u8, u8)>,
    /// `scroll-snap-align` (§6.1) as [x, y]: 0 none, 1 start, 2 end, 3 center.
    pub snap_align: Option<[u8; 2]>,
    /// `scroll-snap-stop: always` (§6.2).
    pub snap_stop: Option<bool>,
    /// `scroll-padding` (§5.2) in px: [top, right, bottom, left] (the snapport's insets).
    pub scroll_padding: Option<[f32; 4]>,
    /// AETHERSTYLE3B (SR115): `column-span` (css-multicol-1 §6.1): true = `all`.
    pub col_span: Option<bool>,
    /// AETHERSTYLE3C (SR122): `box-decoration-break` (css-break-3 §5.4): true = `clone`, false = `slice`.
    pub deco_clone: Option<bool>, /** AETHERLAYOUTGAPBREAKFIXES (SR1277): `break-inside` (css-break-3 §3.2, and the legacy `page-break-inside` / `-webkit-column-break-inside`): true = `avoid` / `avoid-column`, the multicol balancer keeps the box whole. */ pub break_avoid: Option<bool>,
    /// AETHERSTYLE3C (SR122): `text-combine-upright` (css-writing-modes-4 §9.1), inherited: true = `all`.
    pub text_combine: Option<bool>,
    /// AETHERSTYLE3C (SR122): `scroll-margin` (css-scroll-snap-1 §6.3) in px: [top, right, bottom, left] — the
    /// snap area's outsets from the border box.
    pub scroll_margin: Option<[f32; 4]>,
    /// AETHERSTYLE3C (SR122): `container-type` names `scroll-state` (css-conditional-5 §2.1): the box answers
    /// `@container scroll-state()` queries ([`crate::scroll::scroll_state`]).
    pub container_scroll: Option<bool>,
    /// A11YFACE (SR124): `outline-style` (css-ui-4 §4.3) as an [`OUTLINE_NONE`] … [`OUTLINE_DOUBLE`] code;
    /// `auto` ([`OUTLINE_AUTO`]) is the host's focus-ring appearance.
    pub outline_style: Option<u8>,
    /// `outline-width` in px (§4.2: `thin` 1, `medium` 3, `thick` 5).
    pub outline_width: Option<f32>,
    /// `outline-color` (§4.4) as RGBA; `Some(None)` = `currentColor` (and `invert`, which a UA without
    /// colour inversion paints as currentColor).
    pub outline_color: Option<Option<(u8, u8, u8, u8)>>,
    /// AETHERCSSCARETCOLOR (SR1040): `caret-color` (css-ui-4 §4.1, inherited) as RGBA: `Some(Some(c))` a colour (alpha 0 =
    /// `transparent`: no caret), `Some(None)` `auto` / `currentcolor` (the control's ink), None unspecified (inherit).
    pub caret_color: Option<Option<(u8, u8, u8, u8)>>, pub accent_color: Option<Option<(u8, u8, u8)>>, pub isolate: Option<bool>, // SR1268: accent-color (inherited; Some(None) auto), isolation (Some(true) isolate: a stacking context)
    /// `outline-offset` in px (§4.5; a negative offset draws the outline inside the border box).
    pub outline_offset: Option<f32>,
    /// AETHERCSSCURRENTCOLORREST (SR849): bits 0-3 = border side [top, right, bottom, left] colour is `currentColor`, [`CC_BG`] = background-color is; the RGB in `border` / `background` is then a carrier the paint reads replace.
    pub currentcolor: u8,
    /// AETHERCSSWIDECOLORCONTROLSDARK (SR1031): css-color-adjust-1 §2.1 `color-scheme` (inherited): None unspecified (the parent's), Some(bits) bit 0 light, bit 1 dark, Some(0) `normal`; read through `tree::ua_colours`.
    pub color_scheme: Option<u8>, pub sys_color: Option<u8>, pub sys_background: Option<u8>, pub sys_border: Option<(u8, u8)>, // SR1046: system colour keyword slots (index into SYSTEM_COLORS; border = (index, side mask)), resolved by tree::system_color_pass
    /// AETHERTEXTELLIPSISCLAMP (SR1267): `text-overflow` (css-overflow-3 §5, not inherited): 0 clip, 1 ellipsis.
    pub text_overflow: Option<u8>,
    /// AETHERTEXTELLIPSISCLAMP (SR1267): `line-clamp` / `-webkit-line-clamp` (css-overflow-4): low bits N (0 = none), bit 31 [`crate::css::CLAMP_WEBKIT_BOX`] = `display` is `-webkit-box` / `-webkit-inline-box`; read through [`crate::inline::clamp_of`].
    pub line_clamp: Option<u32>,
    /// AETHERCSSBORDERCOLORSTORED (SR1058): a border colour declared on a side with no entry (style none here), kept per side [top, right, bottom, left] as (colour or the grey carrier, currentcolor) for the road that creates the side later (`border-width`, a style longhand, the merge onto an earlier rule's sides).
    pub border_pending: Option<[Option<((u8, u8, u8), bool)>; 4]>, pub collapse_grid: Option<Rc<crate::table::CollapseGrid>>, // AETHERTABLECOLLAPSEBORDERS (SR1274): a collapsed table's border grid (`table::layout_table` writes it after the cascade; the painter reads it)
    /// AETHERLAYOUTREMAINDERS (SR1299): `will-change` bits (1 a stacking context, 2 a fixed / absolute containing block), layout or
    /// paint containment (a containing block and a stacking context), `mix-blend-mode` other than normal (a stacking context;
    /// blending not painted), `aspect-ratio: auto && <ratio>` (a replaced box's natural ratio wins).
    pub will_change: Option<u8>, pub contain_cb: Option<bool>, pub blend: Option<bool>, pub aspect_auto: Option<bool>,
}


/// Every field unspecified (written by hand: a derive would demand `Default` of the host's gradient and
/// shadow types).
impl<H: Host> Default for PaintStyle<H> {
    fn default() -> Self {
        PaintStyle {
            background: None,
            color: None,
            font_size: None,
            weight: None,
            border: None,
            line_height: None,
            bg_image: None,
            bg_image_none: false, bg_more: None,
            hidden: None,
            clip: None,
            underline: None,
            nowrap: None,
            family: None,
            italic: None,
            text_transform: None,
            border_width: None,
            bg_size: None, bg_size_more: None,
            bg_position: None, bg_position_more: None,
            bg_repeat: None, bg_repeat_more: None,
            text_hidden: None, text_indent: None, list_inside: None, first_line_color: None,
            mask_image: None, cursor_urls: None,
            mask_size: None,
            mask_position: None,
            mask_repeat: None,
            text_align: None, text_align_last: None, text_justify: None,
            object_fit: None,
            object_position: None,
            flex_container: None,
            border_style: None,
            radius: None, radius_v: None,
            white_space: None, ws_collapse: None, ws_wrap: None,
            word_break: None,
            overflow_wrap: None, hyphens: None, tab_size: None, line_break: None,
            letter_spacing: None,
            line_through: None, overline: None,
            decoration_color: None, decoration_style: None, decoration_thickness: None, underline_offset: None, underline_position: None, deco_alpha: None,
            ws_lead: None,
            ws_trail: None,
            display_kind: None,
            ua_vmargin: None,
            pct_math: None,
            border_collapse: None,
            caption_side: None,
            border_spacing: None,
            has_width: None,
            position_kind: None,
            z_index: None,
            list_item: None,
            list_style: None, list_image: None,
            bg_gradient: None,
            shadows: None,
            vertical_align: None,
            float: None, flow_root: None,
            opacity: None, contents: None, // AETHERPSEUDOPLACEHOLDERSELECTION (SR1269)
            table_fixed: None,
            bg_alpha: None,
            color_alpha: None,
            border_alpha: None,
            font_size_rel: None,
            used_font_size: None,
            font_rel: None,
            stretch: None, synth_weight: None, synth_style: None, synth_small_caps: None, synth_position: None, small_caps: None, inherit: 0, revert: 0, has_height: None,
            word_spacing: None,
            rtl: None, unicode_bidi: None,
            text_shadows: None,
            marker: None,
            clear: None,
            transform: None,
            tf_translate: None,
            tf_rotate: None,
            tf_scale: None,
            transform_origin: None,
            clip_path: None,
            inset_px: None,
            filter: None,
            backdrop_filter: None,
            overflow: None,
            col_count: None,
            col_width: None,
            col_gap: None,
            col_fill: None,
            col_rule_width: None,
            col_rule_style: None,
            col_rule_color: None,
            writing_mode: None,
            text_orientation: None,
            container_type: None,
            container_name: None,
            contain_size: None,
            scrollbar_gutter: None,
            scroll_smooth: None,
            snap_type: None,
            snap_align: None,
            snap_stop: None,
            scroll_padding: None,
            col_span: None,
            deco_clone: None, break_avoid: None,
            text_combine: None,
            scroll_margin: None,
            container_scroll: None,
            outline_style: None,
            text_overflow: None,
            line_clamp: None,
            outline_width: None,
            outline_color: None, caret_color: None, accent_color: None, isolate: None,
            outline_offset: None,
            currentcolor: 0,
            color_scheme: None, sys_color: None, sys_background: None, sys_border: None,
            border_pending: None, collapse_grid: None,
            will_change: None, contain_cb: None, blend: None, aspect_auto: None, // AETHERLAYOUTREMAINDERS (SR1299)
        }
    }
}

/// A `font-weight` value as specified (css-fonts-4 §2.2).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum FontWeight {
    Abs(u16),
    Bolder,
    Lighter,
}

impl FontWeight {
    /// The computed weight against the parent's (the relative-weight table of §2.2).
    pub fn resolve(self, parent: u16) -> u16 {
        match self {
            FontWeight::Abs(w) => w,
            FontWeight::Bolder => match parent {
                0..=349 => 400,
                350..=549 => 700,
                550..=899 => 900,
                w => w,
            },
            FontWeight::Lighter => match parent {
                0..=99 => parent,
                100..=549 => 100,
                550..=749 => 400,
                _ => 700,
            },
        }
    }
}

/// A list item's `::marker` as author-styled (css-lists-3 §3.1, css-pseudo-4 §3.2). `None` fields
/// fall back to the item's own (inherited) values.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MarkerPaint {
    /// The marker's text from a `content` list; `None` = `content: normal` (the list-style marker).
    pub text: Option<String>,
    /// `content: none`: no marker.
    pub none: bool,
    pub color: Option<(u8, u8, u8)>,
    pub font_size: Option<f32>,
    /// As `PaintStyle::font_size_rel`: (0, f) = f x the item's font-size, (1, f) = f x the root's.
    pub font_size_rel: Option<(u8, f32)>,
    pub weight: Option<FontWeight>,
    pub italic: Option<bool>,
    pub family: Option<u16>,
}

impl MarkerPaint {
    /// The marker's font-size against the list item's.
    pub fn size(&self, item: f32) -> f32 {
        match self.font_size_rel {
            Some((0, f)) => f * item,
            Some((1, f)) => f * 16.0,
            _ => self.font_size.unwrap_or(item),
        }
    }
}


// ---- A11YFACE (SR124): outlines (css-ui-4 §4) ---------------------------------------------------------------
//
// An outline is paint only: it takes no space (§4: "outlines do not take up space"), is drawn just outside the
// border edge grown by `outline-offset` (§4.5), and the UA may draw every outline of a stacking context as its
// final step (CSS 2.2 Appendix E step 10, "implementations that do not draw outlines in steps above must draw
// outlines from this stacking context at this stage") — which is where the host's painter draws them.

/// `outline-style: none` (the initial value) — no outline.
pub const OUTLINE_NONE: u8 = 0;
/// `outline-style: auto` — the UA's focus-ring appearance (the host's `render::focusring`).
pub const OUTLINE_AUTO: u8 = 1;
/// `solid` (and `groove` / `ridge` / `inset` / `outset`, drawn solid).
pub const OUTLINE_SOLID: u8 = 2;
pub const OUTLINE_DASHED: u8 = 3;
pub const OUTLINE_DOTTED: u8 = 4;
pub const OUTLINE_DOUBLE: u8 = 5;
/// `medium`, the initial `outline-width` (§4.2), in px.
pub const OUTLINE_MEDIUM: f32 = LINE_WIDTH_MEDIUM;

/// An `outline-style` keyword (css-ui-4 §4.3: `auto | <outline-line-style>`; `hidden` is not valid for outlines
/// and reads as none).
pub fn outline_style_code(v: &str) -> Option<u8> {
    let v = v.trim();
    let is = |k: &str| v.eq_ignore_ascii_case(k);
    if is("none") || is("hidden") {
        Some(OUTLINE_NONE)
    } else if is("auto") {
        Some(OUTLINE_AUTO)
    } else if is("solid") || is("groove") || is("ridge") || is("inset") || is("outset") {
        Some(OUTLINE_SOLID)
    } else if is("dashed") {
        Some(OUTLINE_DASHED)
    } else if is("dotted") {
        Some(OUTLINE_DOTTED)
    } else if is("double") {
        Some(OUTLINE_DOUBLE)
    } else {
        None
    }
}

/// An `outline-width` keyword in px (`thin` 1, `medium` 3, `thick` 5 — the `<line-width>` values UAs use).
pub fn outline_width_keyword(v: &str) -> Option<f32> {
    let v = v.trim();
    if v.eq_ignore_ascii_case("thin") {
        Some(1.0)
    } else if v.eq_ignore_ascii_case("medium") {
        Some(OUTLINE_MEDIUM)
    } else if v.eq_ignore_ascii_case("thick") {
        Some(5.0)
    } else {
        None
    }
}

/// The outline a box paints.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Outline {
    pub style: u8,
    pub width: f32,
    pub offset: f32,
    /// RGBA; None = currentColor.
    pub color: Option<(u8, u8, u8, u8)>,
}

/// The outline `p` specifies: None for `outline-style: none` (the initial value, so a box nobody styled has
/// none) and for a zero width; an `auto` outline is returned (style [`OUTLINE_AUTO`]) for the host to draw as
/// its focus ring.
pub fn outline_of<H: Host>(p: &PaintStyle<H>) -> Option<Outline> {
    let style = p.outline_style?;
    if style == OUTLINE_NONE {
        return None;
    }
    let width = p.outline_width.unwrap_or(OUTLINE_MEDIUM).max(0.0);
    if width == 0.0 && style != OUTLINE_AUTO {
        return None;
    }
    Some(Outline { style, width, offset: p.outline_offset.unwrap_or(0.0), color: p.outline_color.flatten() })
}

/// The band an outline covers around the border box `bb` = (x, y, w, h): `(inner, outer)` rects. The inner edge
/// is the border box grown by `offset` (§4.5; a negative offset shrinks it, never past the box's centre), the
/// outer edge the inner grown by `width`.
pub fn outline_band(bb: (f32, f32, f32, f32), width: f32, offset: f32) -> ((f32, f32, f32, f32), (f32, f32, f32, f32)) {
    let (x, y, w, h) = bb;
    let o = offset.max(-(w.min(h) / 2.0));
    let inner = (x - o, y - o, (w + 2.0 * o).max(0.0), (h + 2.0 * o).max(0.0));
    let width = width.max(0.0);
    let outer = (inner.0 - width, inner.1 - width, inner.2 + 2.0 * width, inner.3 + 2.0 * width);
    (inner, outer)
}

// ---- AETHERSTYLE2 (SR95): transforms and basic shapes ------------------------------------------------------

/// A length-percentage resolved at paint time: `[px, fraction]` = px + fraction x the reference length.
pub type LenPct = [f32; 2];

/// Resolves a [`LenPct`] against `basis`.
#[inline]
pub fn resolve_lp(v: LenPct, basis: f32) -> f32 {
    v[0] + v[1] * basis
}

/// One transform function (css-transforms-1 §7), flattened to 2D (css-transforms-2 §5).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TransformOp {
    /// `translate()` and its axis forms: x and y as length-percentages of the border box.
    Translate(LenPct, LenPct),
    /// Any other function as the affine `[a b c d e f]` of CSS `matrix()`: (x, y) -> (ax + cy + e, bx + dy + f).
    Matrix([f32; 6]),
}

/// The identity affine.
pub const IDENTITY: [f32; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

/// `p · q` (q applies first).
pub fn mat_mul(p: [f32; 6], q: [f32; 6]) -> [f32; 6] {
    [
        p[0] * q[0] + p[2] * q[1],
        p[1] * q[0] + p[3] * q[1],
        p[0] * q[2] + p[2] * q[3],
        p[1] * q[2] + p[3] * q[3],
        p[0] * q[4] + p[2] * q[5] + p[4],
        p[1] * q[4] + p[3] * q[5] + p[5],
    ]
}

/// The inverse affine; `None` when singular (a `scale(0)` box paints nothing).
pub fn mat_invert(m: [f32; 6]) -> Option<[f32; 6]> {
    let det = m[0] * m[3] - m[1] * m[2];
    if det.abs() < 1e-9 || det.is_nan() {
        return None;
    }
    Some([
        m[3] / det,
        -m[1] / det,
        -m[2] / det,
        m[0] / det,
        (m[2] * m[5] - m[3] * m[4]) / det,
        (m[1] * m[4] - m[0] * m[5]) / det,
    ])
}

/// Applies an affine to a point.
#[inline]
pub fn mat_apply(m: [f32; 6], x: f32, y: f32) -> (f32, f32) {
    (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5])
}

/// (sin, cos) of an angle in radians: reduced to [-pi/2, pi/2] and summed as a Taylor series to x^13
/// (error below 1e-7 there) — a `no_std` core has no libm.
pub fn sin_cos(x: f32) -> (f32, f32) {
    use core::f64::consts::{FRAC_PI_2, PI, TAU};
    let x = x as f64;
    // beyond ~1e7 rad an f32 angle has no fractional turn left to resolve
    if !x.is_finite() || x.abs() > 1e7 {
        return (0.0, 1.0);
    }
    let q = x / TAU;
    let qi = if q >= 0.0 { (q + 0.5) as i64 } else { (q - 0.5) as i64 } as f64;
    let mut r = x - TAU * qi;
    while r > PI {
        r -= TAU;
    }
    while r < -PI {
        r += TAU;
    }
    // sin(pi - r) = sin r, cos(pi - r) = -cos r
    let (r, flip) = if r > FRAC_PI_2 {
        (PI - r, true)
    } else if r < -FRAC_PI_2 {
        (-PI - r, true)
    } else {
        (r, false)
    };
    let r2 = r * r;
    let mut s = 0.0f64;
    let mut c = 0.0f64;
    let mut ts = r;
    let mut tc = 1.0f64;
    for k in 0..7 {
        s += ts;
        c += tc;
        let n = (2 * k + 2) as f64;
        ts *= -r2 / (n * (n + 1.0));
        tc *= -r2 / ((n - 1.0) * n);
    }
    (s as f32, if flip { -c as f32 } else { c as f32 })
}

/// sqrt by Newton's iteration (no libm); 0 for x <= 0.
pub fn sqrt(x: f32) -> f32 {
    if x <= 0.0 || x.is_nan() {
        return 0.0;
    }
    let x = x as f64;
    let mut g = if x > 1.0 { x / 2.0 } else { 1.0 };
    for _ in 0..40 {
        let n = 0.5 * (g + x / g);
        if (n - g).abs() <= 1e-12 * n {
            g = n;
            break;
        }
        g = n;
    }
    g as f32
}

impl TransformOp {
    /// The function's affine for a `w` x `h` border box.
    pub fn matrix(&self, w: f32, h: f32) -> [f32; 6] {
        match *self {
            TransformOp::Translate(x, y) => [1.0, 0.0, 0.0, 1.0, resolve_lp(x, w), resolve_lp(y, h)],
            TransformOp::Matrix(m) => m,
        }
    }
}

/// A `circle()`/`ellipse()` radius (css-shapes-1 §3.1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ShapeRadius {
    Len(LenPct),
    ClosestSide,
    FarthestSide,
}

/// A `clip-path` basic shape against the border box (css-shapes-1 §3.1).
#[derive(Clone, Debug, PartialEq)]
pub enum ClipShape {
    /// `inset(t r b l [round r])`: insets (fractions of the box height / width) and one corner radius.
    Inset([LenPct; 4], LenPct),
    /// `circle(r at x y)`: a percentage radius is of sqrt((w^2 + h^2) / 2).
    Circle(ShapeRadius, [LenPct; 2]),
    /// `ellipse(rx ry at x y)`.
    Ellipse(ShapeRadius, ShapeRadius, [LenPct; 2]),
    /// `polygon(x y, ...)`, the nonzero fill rule (`evenodd` when the flag is set).
    Polygon(Vec<[LenPct; 2]>, bool),
}

impl ClipShape {
    /// Whether the box-local point (x, y) of a `w` x `h` border box is inside the shape.
    pub fn contains(&self, x: f32, y: f32, w: f32, h: f32) -> bool {
        match self {
            ClipShape::Inset(ins, round) => {
                let (t, r, b, l) = (resolve_lp(ins[0], h), resolve_lp(ins[1], w), resolve_lp(ins[2], h), resolve_lp(ins[3], w));
                let (x0, y0, x1, y1) = (l, t, w - r, h - b);
                if x < x0 || x >= x1 || y < y0 || y >= y1 {
                    return false;
                }
                let rad = resolve_lp(*round, w).min((x1 - x0) / 2.0).min((y1 - y0) / 2.0).max(0.0);
                if rad <= 0.0 {
                    return true;
                }
                let cx = if x < x0 + rad { x0 + rad } else if x > x1 - rad { x1 - rad } else { return true };
                let cy = if y < y0 + rad { y0 + rad } else if y > y1 - rad { y1 - rad } else { return true };
                let (dx, dy) = (x - cx, y - cy);
                dx * dx + dy * dy <= rad * rad
            }
            ClipShape::Circle(r, c) => {
                let (cx, cy) = (resolve_lp(c[0], w), resolve_lp(c[1], h));
                let rad = match r {
                    ShapeRadius::Len(v) => v[0] + v[1] * sqrt((w * w + h * h) / 2.0),
                    ShapeRadius::ClosestSide => cx.min(w - cx).min(cy).min(h - cy).max(0.0),
                    ShapeRadius::FarthestSide => cx.max(w - cx).max(cy).max(h - cy),
                };
                let (dx, dy) = (x - cx, y - cy);
                dx * dx + dy * dy <= rad * rad
            }
            ClipShape::Ellipse(rx, ry, c) => {
                let (cx, cy) = (resolve_lp(c[0], w), resolve_lp(c[1], h));
                let axis = |r: &ShapeRadius, c: f32, len: f32| -> f32 {
                    match r {
                        ShapeRadius::Len(v) => resolve_lp(*v, len),
                        ShapeRadius::ClosestSide => c.min(len - c).max(0.0),
                        ShapeRadius::FarthestSide => c.max(len - c),
                    }
                };
                let (ax, ay) = (axis(rx, cx, w), axis(ry, cy, h));
                if ax <= 0.0 || ay <= 0.0 {
                    return false;
                }
                let (dx, dy) = ((x - cx) / ax, (y - cy) / ay);
                dx * dx + dy * dy <= 1.0
            }
            ClipShape::Polygon(pts, evenodd) => {
                if pts.len() < 3 {
                    return false;
                }
                let mut winding = 0i32;
                let mut crossings = 0u32;
                for i in 0..pts.len() {
                    let (ax, ay) = (resolve_lp(pts[i][0], w), resolve_lp(pts[i][1], h));
                    let j = (i + 1) % pts.len();
                    let (bx, by) = (resolve_lp(pts[j][0], w), resolve_lp(pts[j][1], h));
                    if (ay <= y) != (by <= y) {
                        let t = (y - ay) / (by - ay);
                        if x < ax + t * (bx - ax) {
                            crossings += 1;
                            winding += if by > ay { 1 } else { -1 };
                        }
                    }
                }
                if *evenodd { crossings % 2 == 1 } else { winding != 0 }
            }
        }
    }
}

impl<H: Host> PaintStyle<H> {
    /// The box's transformation matrix in border-box-local px (css-transforms-2 §6: translate, rotate,
    /// scale, then `transform`, about the transform-origin); `None` = no transform (or one that is the
    /// identity).
    pub fn transform_matrix(&self, w: f32, h: f32) -> Option<[f32; 6]> {
        let mut m = IDENTITY;
        for op in [self.tf_translate, self.tf_rotate, self.tf_scale].into_iter().flatten() {
            m = mat_mul(m, op.matrix(w, h));
        }
        for op in self.transform.iter().flatten() {
            m = mat_mul(m, op.matrix(w, h));
        }
        if m == IDENTITY {
            return None;
        }
        let o = self.transform_origin.unwrap_or([[0.0, 0.5], [0.0, 0.5]]);
        let (ox, oy) = (resolve_lp(o[0], w), resolve_lp(o[1], h));
        Some(mat_mul(mat_mul([1.0, 0.0, 0.0, 1.0, ox, oy], m), [1.0, 0.0, 0.0, 1.0, -ox, -oy]))
    }
}

// ---- AETHERFONTSYNTHESISPROPERTY (LEDGER SR750): the inherited font-synthesis mask (named tail block) ----

/// AETHERFONTSYNTHESISPROPERTY (SR750): the inherited font-synthesis mask's bits — set = that synthesis is `none`;
/// 0 is the initial `weight style` (css-fonts-4 §6).
pub const NO_SYNTH_WEIGHT: u8 = 1;
pub const NO_SYNTH_STYLE: u8 = 2;

impl<H: Host> PaintStyle<H> {
    /// AETHERFONTSYNTHESISPROPERTY (SR750): the font-synthesis mask this box carries given its parent's `inherited`
    /// one: a declared longhand sets (`none`) or clears (`auto`) its bit, an undeclared one keeps the parent's
    /// (font-synthesis is inherited).
    pub fn no_synth(&self, inherited: u8) -> u8 {
        let bit = |v: Option<bool>, b: u8, m: u8| match v {
            Some(true) => m & !b,
            Some(false) => m | b,
            None => m,
        };
        bit(self.synth_style, NO_SYNTH_STYLE, bit(self.synth_weight, NO_SYNTH_WEIGHT, inherited))
    }
}

// ---- AETHERFONTVARIANTSMALLCAPS (LEDGER SR800): the inherited caps mask beside the synthesis mask (named tail block) ----

/// AETHERFONTVARIANTSMALLCAPS (SR800): the inherited caps mask's bits — `CAPS_SMALL` = css-fonts-4 §6.6
/// `font-variant-caps: small-caps` (`PaintStyle::small_caps`), `CAPS_NO_SYNTH` = `font-synthesis-small-caps: none`
/// (SR772's `synth_small_caps`). Its own field, not a third `no_synth` bit: `no_synth` keys the face caches
/// (`FontSel`), and small caps is a split of the text road, never a different face.
pub const CAPS_SMALL: u8 = 1;
pub const CAPS_NO_SYNTH: u8 = 2;

impl<H: Host> PaintStyle<H> {
    /// AETHERFONTVARIANTSMALLCAPS (SR800): the caps mask this box carries given its parent's `inherited` one, as
    /// [`PaintStyle::no_synth`] does: a declared value sets or clears its bit, an undeclared one keeps the parent's
    /// (both properties inherit).
    pub fn caps(&self, inherited: u8) -> u8 {
        let bit = |v: Option<bool>, b: u8, m: u8| match v {
            Some(true) => m | b,
            Some(false) => m & !b,
            None => m,
        };
        bit(self.synth_small_caps.map(|auto| !auto), CAPS_NO_SYNTH, self.small_caps.map_or(inherited, |c| inherited & !(CAPS_SMALL | CAPS_ALL) | c.mask()))
    }
}

/// AETHERFONTVARIANTSMALLCAPS (SR800): small capitals are synthesized when the run is `small-caps` and the synthesis
/// is not `none` (Chromium likewise draws the lowercase as is under `font-synthesis-small-caps: none`); SR806: the bits, 0 off.
pub fn small_caps_synth(caps: u8) -> u8 {
    if caps & CAPS_NO_SYNTH != 0 { 0 } else { caps & (CAPS_SMALL | CAPS_ALL) }
}

// ---- AETHERFONTVARIANTCAPSALL (LEDGER SR806): the seven font-variant-caps values, the mask derived (named tail block) ----

/// AETHERFONTVARIANTCAPSALL (SR806): the caps-mask bit of `all-small-caps` / `all-petite-caps`: the uppercase letters are
/// synthesized small too (`inline::small_caps_segments`'s `all`). Set only beside `CAPS_SMALL`.
pub const CAPS_ALL: u8 = 4;

/// AETHERFONTVARIANTCAPSALL (SR806): css-fonts-4 §6.6 `font-variant-caps`, the value `PaintStyle::small_caps` stores.
/// The face has no GSUB feature selection, so as Chromium does without `smcp` / `pcap` (recalled): small-caps and
/// petite-caps synthesize the lowercase, the all-* pair every letter, unicase and titling-caps render normal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Caps {
    Normal,
    SmallCaps,
    AllSmallCaps,
    PetiteCaps,
    AllPetiteCaps,
    Unicase,
    TitlingCaps,
}

impl Caps {
    /// AETHERFONTVARIANTCAPSALL (SR806): the keyword's value (ASCII lowercase expected), None for any other word.
    pub fn of(k: &str) -> Option<Caps> {
        Some(match k {
            "normal" => Caps::Normal,
            "small-caps" => Caps::SmallCaps,
            "all-small-caps" => Caps::AllSmallCaps,
            "petite-caps" => Caps::PetiteCaps,
            "all-petite-caps" => Caps::AllPetiteCaps,
            "unicase" => Caps::Unicase,
            "titling-caps" => Caps::TitlingCaps,
            _ => return None,
        })
    }

    /// AETHERFONTVARIANTCAPSALL (SR806): the computed keyword (getComputedStyle's `fontVariantCaps`).
    pub fn word(self) -> &'static str {
        match self {
            Caps::Normal => "normal",
            Caps::SmallCaps => "small-caps",
            Caps::AllSmallCaps => "all-small-caps",
            Caps::PetiteCaps => "petite-caps",
            Caps::AllPetiteCaps => "all-petite-caps",
            Caps::Unicase => "unicase",
            Caps::TitlingCaps => "titling-caps",
        }
    }

    /// AETHERFONTVARIANTCAPSALL (SR806): the caps-mask bits this value sets (`PaintStyle::caps` clears both first):
    /// petite as its small twin, unicase / titling-caps none (no synthesis).
    pub fn mask(self) -> u8 {
        match self {
            Caps::SmallCaps | Caps::PetiteCaps => CAPS_SMALL,
            Caps::AllSmallCaps | Caps::AllPetiteCaps => CAPS_SMALL | CAPS_ALL,
            Caps::Normal | Caps::Unicase | Caps::TitlingCaps => 0,
        }
    }
}

// ---- AETHERCSSWIDELONGHANDS (LEDGER SR815): the explicit inherit of the font longhands, one bit per field (named tail block) ----

/// AETHERCSSWIDELONGHANDS (SR815): css-cascade-4 §7.3.1 `inherit` (and §7.3.3 `unset` on an inherited property) is a
/// VALUE: the field takes its parent's computed value, beating an earlier rule and the tag's UA default, where a None
/// field means "unspecified: the tag's default". `PaintStyle::inherit` holds one bit per font field; a value beats the
/// bit (`inherits` is false while the field holds one), so a later longhand in the same block wins without its arm
/// knowing, and `merge_paint` carries "later wins" both ways (`merge_inherit`).
pub const INHERIT_ITALIC: u32 = 1;
pub const INHERIT_WEIGHT: u32 = 2;
pub const INHERIT_STRETCH: u32 = 4;
pub const INHERIT_SMALL_CAPS: u32 = 8;
pub const INHERIT_FONT_SIZE: u32 = 16;
pub const INHERIT_LINE_HEIGHT: u32 = 32;
pub const INHERIT_FAMILY: u32 = 64;
/// AETHERCSSWIDECOLOR (SR823): `color` (inherited; its tag road is the `a` element's UA link blue). Not in INHERIT_FONT.
pub const INHERIT_COLOR: u32 = 128;
/// AETHERCSSWIDEINHERITEDREST (SR831): `white-space` (inherited; its tag road is `default_white_space`: pre / nobr / textarea).
pub const INHERIT_WHITE_SPACE: u32 = 256;
/// AETHERCSSWIDEINHERITEDREST (SR831): `direction` (inherited; its tag road is `default_rtl`: the `dir` attribute).
pub const INHERIT_DIRECTION: u32 = 512;
/// AETHERCSSWIDEINHERITEDREST (SR831): `list-style-type` (inherited; its tag road is the ul / menu / dir depth and ol match).
pub const INHERIT_LIST_STYLE: u32 = 1024; pub const INHERIT_COLOR_SCHEME: u32 = 2048; // SR1031: `color-scheme` (inherited; its UA road is `tree::ua_colours`)
/// AETHERCSSCARETCOLOR (SR1040): `caret-color` (inherited; no tag road). Not in INHERIT_FONT. (bit 8192 at the fold: 2048 is SR1031, 4096 SR1045)
pub const INHERIT_CARET_COLOR: u32 = 8192;
/// AETHERCSSWIDELONGHANDS (SR815): every font field `font: inherit` / `font: unset` reaches.
pub const INHERIT_FONT: u32 = 127;

/// AETHERCSSWIDELONGHANDS (SR815): the inherit bit of a font longhand (`font-variant`: its caps half), else 0.
pub fn inherit_bit(prop: &str) -> u32 {
    match prop {
        "font-style" => INHERIT_ITALIC,
        "font-weight" => INHERIT_WEIGHT,
        "font-stretch" => INHERIT_STRETCH,
        "font-variant" | "font-variant-caps" => INHERIT_SMALL_CAPS,
        "font-size" => INHERIT_FONT_SIZE,
        "line-height" => INHERIT_LINE_HEIGHT,
        "font-family" => INHERIT_FAMILY,
        "color" => INHERIT_COLOR,
        "white-space" | "white-space-collapse" | "text-wrap-mode" | "text-wrap" => INHERIT_WHITE_SPACE,
        "direction" => INHERIT_DIRECTION,
        "list-style-type" | "list-style" => INHERIT_LIST_STYLE, "color-scheme" => INHERIT_COLOR_SCHEME, "text-underline-position" => INHERIT_UNDERLINE_POSITION, "caret-color" => INHERIT_CARET_COLOR, "text-underline-offset" => INHERIT_UNDERLINE_OFFSET, "text-align-last" => INHERIT_TEXT_ALIGN_LAST, "text-justify" => INHERIT_TEXT_JUSTIFY,
        _ => 0,
    }
}

impl<H: Host> PaintStyle<H> {
    /// AETHERCSSWIDELONGHANDS (SR815): the inherit bits whose field holds a value here (the size: `font_size` or its
    /// relative mark `font_size_rel`).
    pub fn valued(&self) -> u32 {
        let on = |v: bool, bit: u32| if v { bit } else { 0 };
        on(self.italic.is_some(), INHERIT_ITALIC)
            | on(self.weight.is_some(), INHERIT_WEIGHT)
            | on(self.stretch.is_some(), INHERIT_STRETCH)
            | on(self.small_caps.is_some(), INHERIT_SMALL_CAPS)
            | on(self.font_size.is_some() || self.font_size_rel.is_some(), INHERIT_FONT_SIZE)
            | on(self.line_height.is_some(), INHERIT_LINE_HEIGHT)
            | on(self.family.is_some(), INHERIT_FAMILY)
            | on(self.color.is_some(), INHERIT_COLOR)
            | on(self.white_space.is_some() || self.ws_collapse.is_some() || self.ws_wrap.is_some(), INHERIT_WHITE_SPACE)
            | on(self.rtl.is_some(), INHERIT_DIRECTION)
            | on(self.list_style.is_some(), INHERIT_LIST_STYLE) | on(self.color_scheme.is_some(), INHERIT_COLOR_SCHEME) | on(self.underline_position.is_some(), INHERIT_UNDERLINE_POSITION) | on(self.caret_color.is_some(), INHERIT_CARET_COLOR) | on(self.underline_offset.is_some(), INHERIT_UNDERLINE_OFFSET) | on(self.text_align_last.is_some(), INHERIT_TEXT_ALIGN_LAST) | on(self.text_justify.is_some(), INHERIT_TEXT_JUSTIFY)
    }

    /// AETHERCSSWIDELONGHANDS (SR815): this style explicitly inherits the field of `bit` (the bit is set and no later
    /// value replaced it): the walkers take the parent's computed value, not the tag default.
    pub fn inherits(&self, bit: u32) -> bool {
        (self.inherit & bit & !self.valued()) != 0
    }

    /// AETHERCSSWIDELONGHANDS (SR815): writes the explicit inherit of `bits`: their fields lose any earlier value.
    pub fn set_inherit(&mut self, bits: u32) {
        if bits & INHERIT_ITALIC != 0 {
            self.italic = None;
        }
        if bits & INHERIT_WEIGHT != 0 {
            self.weight = None;
        }
        if bits & INHERIT_STRETCH != 0 {
            self.stretch = None;
        }
        if bits & INHERIT_SMALL_CAPS != 0 {
            self.small_caps = None;
        }
        if bits & INHERIT_FONT_SIZE != 0 {
            self.font_size = None;
            self.font_size_rel = None;
        }
        if bits & INHERIT_LINE_HEIGHT != 0 {
            self.line_height = None;
        }
        if bits & INHERIT_FAMILY != 0 {
            self.family = None;
        }
        if bits & INHERIT_COLOR != 0 { self.color = None; self.color_alpha = None; }
        if bits & INHERIT_WHITE_SPACE != 0 { self.white_space = None; self.nowrap = None; self.ws_collapse = None; self.ws_wrap = None; } // SR831: the arm's pair
        if bits & INHERIT_DIRECTION != 0 { self.rtl = None; }
        if bits & INHERIT_LIST_STYLE != 0 { self.list_style = None; } if bits & INHERIT_COLOR_SCHEME != 0 { self.color_scheme = None; } if bits & INHERIT_UNDERLINE_POSITION != 0 { self.underline_position = None; } if bits & INHERIT_CARET_COLOR != 0 { self.caret_color = None; } if bits & INHERIT_UNDERLINE_OFFSET != 0 { self.underline_offset = None; } if bits & INHERIT_TEXT_ALIGN_LAST != 0 { self.text_align_last = None; } if bits & INHERIT_TEXT_JUSTIFY != 0 { self.text_justify = None; }
        self.inherit |= bits; self.revert &= !bits; // SR1028: a later inherit beats an earlier revert
    }

    /// AETHERCSSWIDELONGHANDS (SR815): `merge_paint`'s half for the bits, after its Somes are copied: `src` is the later
    /// declaration, so a value it gives clears this style's bit, and an explicit inherit it gives clears this style's
    /// earlier value and sets the bit.
    pub fn merge_inherit(&mut self, src: &Self) {
        let valued = src.valued();
        self.inherit &= !valued; self.revert &= !valued; // SR1028: a later value beats an earlier revert
        self.set_inherit(src.inherit & !valued); self.set_revert(src.revert & !valued); // SR1028: the revert erase on merge
    }
}

/// AETHERCSSWIDELONGHANDS (SR815): a tag-default road (`default_family` / `default_weight` / `default_italic` / the UA
/// font size) unless the paint explicitly inherits that field: then the parent's computed value as is.
pub fn or_tag<H: Host, T>(paint: Option<&PaintStyle<H>>, bit: u32, inherited: T, tag_default: impl FnOnce(T) -> T) -> T {
    if paint.is_some_and(|p| p.inherits(bit)) {
        inherited
    } else {
        tag_default(inherited)
    }
}

// ---- AETHERLINEHEIGHTZERO (LEDGER SR843): the line-height encoding's author zero, apart from normal (named tail block) ----

/// AETHERLINEHEIGHTZERO (SR843): `PaintStyle::line_height` is one f32 in a sign encoding (css.rs `line-height` arm):
/// > 0 a <number> (x the element's own font size), < 0 -(px) for a length / % (inherited as is), 0.0 `normal` (every
/// default and literal 0.0 means normal), and this marker an author `0` / `0px` / `0%`: a zero line box (CSS 2.2
/// §10.8.1; Chromium stacks the lines and reads `0px`). It is negative, so it rides the length road, and != 0.0, so the
/// `normal` tests read it as a value; the length resolvers read it as exactly 0 px through [`line_height_length_px`].
pub const LINE_HEIGHT_ZERO: f32 = -f32::MIN_POSITIVE;

/// AETHERLINEHEIGHTZERO (SR843): the px of an encoded length (`mult` < 0): -mult, the author-zero marker exactly 0.0.
pub fn line_height_length_px(mult: f32) -> f32 {
    if mult == LINE_HEIGHT_ZERO { 0.0 } else { -mult }
}

/// AETHERLINEHEIGHTZERO (SR843): the arm's write for an author value: a RAW zero (`0`, `0px`, `0%`) is
/// [`LINE_HEIGHT_ZERO`], anything else its `encoded` form (SR1017: the arm refuses a negative before this call).
pub fn line_height_zero_or(raw: f32, encoded: f32) -> f32 {
    if raw == 0.0 { LINE_HEIGHT_ZERO } else { encoded }
}

// ---- AETHERCSSWIDEREVERT (LEDGER SR1028): css-cascade-4 §7.3.2 revert rolls an inherit-bit field back to the tag road (named tail block) ----

impl<H: Host> PaintStyle<H> {
    /// AETHERCSSWIDEREVERT (SR1028): writes `revert` on the fields of `bits`: their earlier values go through
    /// [`PaintStyle::set_inherit`]'s per-bit clear, the inherit bit is dropped (so [`or_tag`] takes the tag road: the
    /// UA origin Aether keeps per tag; with no tag road the parent's, i.e. unset), and the `revert` mark carries the
    /// erase through `merge_paint` (`merge_inherit`), which copies only Somes. A later value or inherit clears the mark.
    pub fn set_revert(&mut self, bits: u32) {
        self.set_inherit(bits);
        self.inherit &= !bits;
        self.revert |= bits;
    }
}

// ---- AETHERCSSCURRENTCOLORREST (LEDGER SR849): border / background currentColor marker (named tail block) ----

/// The four border-side bits of [`PaintStyle::currentcolor`].
pub const CC_SIDES: u8 = 15;
/// The background-color bit of [`PaintStyle::currentcolor`].
pub const CC_BG: u8 = 16;

/// The border sides as painted: a side whose bit is set in `cc` takes the element's ink (css-color-4 §6.2
/// `currentColor`, the computed `color`); the others keep their colour.
pub fn border_ink(mut sides: [Option<(f32, (u8, u8, u8))>; 4], cc: u8, ink: (u8, u8, u8)) -> [Option<(f32, (u8, u8, u8))>; 4] {
    for (i, side) in sides.iter_mut().enumerate() {
        if cc & (1 << i) != 0 {
            if let Some((_, c)) = side {
                *c = ink;
            }
        }
    }
    sides
}

/// The background colour as painted: the element's ink when [`CC_BG`] is set in `cc`, else `c`.
pub fn bg_ink(c: (u8, u8, u8), cc: u8, ink: (u8, u8, u8)) -> (u8, u8, u8) {
    if cc & CC_BG != 0 { ink } else { c }
}

impl<H: Host> PaintStyle<H> {
    /// merge_paint's carry: the side bits follow a later rule's `border` and [`CC_BG`] its `background` (the
    /// fields' own later-wins copy when Some); a later rule with neither keeps the earlier bits.
    pub fn merge_currentcolor(&mut self, src: &Self) {
        if src.border.is_some() {
            self.currentcolor = (self.currentcolor & !CC_SIDES) | (src.currentcolor & CC_SIDES);
        }
        if src.background.is_some() {
            self.currentcolor = (self.currentcolor & !CC_BG) | (src.currentcolor & CC_BG);
        }
    }
}

// ---- AETHERCOLORSCHEMESYSTEMCOLORS (LEDGER SR1046): the system colour slots follow their field through merge_paint (named tail block) ----

impl<H: Host> PaintStyle<H> {
    /// AETHERCOLORSCHEMESYSTEMCOLORS (SR1046): merge_paint's carry for the system colour slots (css-color-4 §6.2), the
    /// [`PaintStyle::merge_currentcolor`] shape: a later block that writes `color` / `background` / `border` carries its
    /// slot (None when it wrote a plain colour, so `color: red` after `color: CanvasText` clears it); a later block that
    /// writes none of them keeps the earlier slots.
    pub fn merge_system_colors(&mut self, src: &Self) {
        if src.color.is_some() {
            self.sys_color = src.sys_color;
        }
        if src.background.is_some() {
            self.sys_background = src.sys_background;
        }
        if src.border.is_some() {
            self.sys_border = src.sys_border;
        }
    }
}

// ---- AETHERCSSTEXTUNDERLINEOFFSET (LEDGER SR1045): the explicit inherit of text-underline-position (named tail block) ----

/// AETHERCSSTEXTUNDERLINEOFFSET (SR1045): `text-underline-position` (inherited; no tag road: a None field takes the
/// parent's value in the render walk), so `inherit` / `unset` clear an earlier value through `set_inherit` (SR823's shape).
pub const INHERIT_UNDERLINE_POSITION: u32 = 4096;

// ---- AETHERCSSBACKGROUNDMULTILAYER (LEDGER SR1052): background-image is a comma layer list, painted bottom-up (named tail block) ----

/// AETHERCSSBACKGROUNDMULTILAYER (SR1052): one background layer past the first (css-backgrounds-3 §2.2 / §3.3).
#[derive(Debug, Clone)]
pub enum BgLayer<H: Host> {
    Url(String),
    Gradient(H::Gradient),
}

/// A borrowed layer for the painter: the first layer lives in `bg_image` / `bg_gradient`, the rest in `bg_more`.
/// AETHERCSSBACKGROUNDLAYERPROPS (SR1070): with its own background-size / -position / -repeat (the longhand list's
/// value at the layer's index, the list repeated cyclically; None = unspecified, the initial).
pub struct BgLayerRef<'a, H: Host> {
    url: Option<&'a str>,
    gradient: Option<&'a H::Gradient>,
    pub size: Option<&'a str>,
    pub position: Option<&'a str>,
    pub repeat: Option<u8>,
}

impl<'a, H: Host> BgLayerRef<'a, H> {
    pub fn url(&self) -> Option<&'a str> {
        self.url
    }

    pub fn gradient(&self) -> Option<&'a H::Gradient> {
        self.gradient
    }
}

impl<H: Host> PaintStyle<H> {
    /// The layers in paint order, bottom first: `bg_more` reversed, then the gradient field, then the url field (the
    /// first layer of a list is painted last, on top; the two fields keep their pre-list order, the image over the
    /// gradient). SR1070: the first layer's fields are layer 0, `bg_more[i]` layer i + 1 (`bg_layer_ref`'s index).
    pub fn bg_layers_bottom_up(&self) -> Vec<BgLayerRef<'_, H>> {
        let more: &[BgLayer<H>] = self.bg_more.as_deref().unwrap_or(&[]);
        let mut out: Vec<BgLayerRef<'_, H>> = more
            .iter()
            .enumerate()
            .rev()
            .map(|(i, l)| match l {
                BgLayer::Url(u) => self.bg_layer_ref(i + 1, Some(u.as_str()), None),
                BgLayer::Gradient(g) => self.bg_layer_ref(i + 1, None, Some(g)),
            })
            .collect();
        if let Some(Some(g)) = self.bg_gradient.as_ref() {
            out.push(self.bg_layer_ref(0, None, Some(g)));
        }
        if let Some(u) = self.bg_image.as_deref() {
            out.push(self.bg_layer_ref(0, Some(u), None));
        }
        out
    }

    /// Whether any layer is a url image (its pixels arrive later).
    pub fn has_bg_url(&self) -> bool {
        self.bg_image.is_some() || self.bg_more.iter().flatten().any(|l| matches!(l, BgLayer::Url(_)))
    }
}

// ---- AETHERCSSBACKGROUNDLAYERPROPS (LEDGER SR1070): background-repeat / -position / -size are per-layer lists (named tail block) ----

/// AETHERCSSBACKGROUNDLAYERPROPS (SR1070): css-backgrounds-3 §2.3: the value for layer `k` of a list whose first value is
/// `first` and whose values 2..n are `more`: the list is repeated cyclically when shorter than the layer count (values
/// past the last layer are never asked for).
fn bg_list_at<T>(first: Option<T>, mut more: impl ExactSizeIterator<Item = T>, k: usize) -> Option<T> {
    match k % (1 + more.len()) {
        0 => first,
        i => more.nth(i - 1),
    }
}

impl<H: Host> PaintStyle<H> {
    /// AETHERCSSBACKGROUNDLAYERPROPS (SR1070): the painter's ref for layer `k` (0 = the first layer's fields), carrying
    /// that layer's repeat / position / size from the first-layer fields and their `_more` lists.
    fn bg_layer_ref<'a>(&'a self, k: usize, url: Option<&'a str>, gradient: Option<&'a H::Gradient>) -> BgLayerRef<'a, H> {
        BgLayerRef {
            url,
            gradient,
            size: bg_list_at(self.bg_size.as_deref(), self.bg_size_more.as_deref().unwrap_or(&[]).iter().map(String::as_str), k),
            position: bg_list_at(
                self.bg_position.as_deref(),
                self.bg_position_more.as_deref().unwrap_or(&[]).iter().map(String::as_str),
                k,
            ),
            repeat: bg_list_at(self.bg_repeat, self.bg_repeat_more.as_deref().unwrap_or(&[]).iter().copied(), k),
        }
    }
}


// ---- AETHERCSSBORDERCOLORSTORED (LEDGER SR1058): a control's theme frame takes the pending border colour (named tail block) ----

/// AETHERCSSBORDERCOLORSTORED (SR1058): the 1px theme frame a control paints when the author gave it no side: each side
/// takes its pending colour (`PaintStyle::border_pending`; the element's ink when the entry is currentcolor), else
/// Chromium's #767676. Before SR1058 a lone `border-color` fabricated the author frame; now the colour waits in the store.
/// Trunk-merge seam with AETHERCSSWIDECOLORCONTROLSDARK (SR1031): the theme colour is the caller's `frame` (the
/// scheme's `ua_colours(..).frame`: #767676 light, #858585 dark) instead of a #767676 literal.
pub fn pending_frame(pending: Option<[Option<((u8, u8, u8), bool)>; 4]>, ink: (u8, u8, u8), frame: (u8, u8, u8)) -> [Option<(f32, (u8, u8, u8))>; 4] {
    let p = pending.unwrap_or([None; 4]);
    let mut sides = [Some((1.0, frame)); 4];
    for (i, side) in sides.iter_mut().enumerate() {
        if let Some((c, cc)) = p[i] {
            *side = Some((1.0, if cc { ink } else { c }));
        }
    }
    sides
}

// ---- AETHERCSSOMTEXTUNDERLINEOFFSETINHERIT (LEDGER SR1116): the explicit inherit of text-underline-offset (named tail block) ----

/// AETHERCSSOMTEXTUNDERLINEOFFSETINHERIT (SR1116): `text-underline-offset` is inherited (css-text-decor-4 §2.6; no tag
/// road: a None field takes the parent's value in the render and report walks), so `inherit` / `unset` clear an earlier
/// value through `set_inherit` in SR1045's `INHERIT_UNDERLINE_POSITION` shape (the next free bit after SR1040's 8192).
pub const INHERIT_UNDERLINE_OFFSET: u32 = 16384;

// ---- AETHERCSSLINEWIDTHONETABLE (LEDGER SR1084): the ONE <line-width> medium (named tail block) ----

/// AETHERCSSLINEWIDTHONETABLE (SR1084): `medium` of the ONE `<line-width>` grammar css-backgrounds-3 §4.3, css-ui-4 §4.1
/// and css-multicol-1 §5.2 share (Chromium 3px), in px: read by [`outline_width_keyword`] (through the
/// [`OUTLINE_MEDIUM`] alias) and by css.rs `border_medium`. Before SR1084 the 3.0 lived as `OUTLINE_MEDIUM` and as
/// border_medium's parse of the SR832 `"3px"` row.
pub const LINE_WIDTH_MEDIUM: f32 = 3.0;

// ---- AETHERTEXTALIGNLASTWIDE (LEDGER SR1168): the explicit inherit of text-align-last (named tail block) ----

/// AETHERTEXTALIGNLASTWIDE (SR1168): `text-align-last` is inherited (css-text-3 §7.2; no tag road: tree.rs takes the
/// parent's value for a None field), so `inherit` / `unset` / `revert` clear an earlier value through css.rs `css_wide`
/// and `set_inherit` / `set_revert` in SR1116's [`INHERIT_UNDERLINE_OFFSET`] shape (the next free bit after its 16384).
pub const INHERIT_TEXT_ALIGN_LAST: u32 = 32768;

// ---- AETHERTEXTJUSTIFYWIDE (LEDGER SR1188): the explicit inherit of text-justify (named tail block) ----

/// AETHERTEXTJUSTIFYWIDE (SR1188): `text-justify` is inherited (css-text-3 §7.4; no tag road: tree.rs takes the parent's
/// value for a None field), so `inherit` / `unset` / `revert` clear an earlier value through css.rs `css_wide` and
/// `set_inherit` / `set_revert` in SR1168's [`INHERIT_TEXT_ALIGN_LAST`] shape (the next free bit after its 32768).
pub const INHERIT_TEXT_JUSTIFY: u32 = 65536;

// ---- AETHERCSSIMAGESETCURSOR (LEDGER SR1259): the one reader of an image-set layer's canonical string (named tail block) ----

/// AETHERCSSIMAGESETCURSOR (SR1259): the options of a canonical `image-set(` layer string (css.rs `image_set_url` writes it):
/// (resolution in dppx, the `type()` when given, the url); None for a plain url.
pub fn image_set_options(url: &str) -> Option<Vec<(f32, Option<&str>, &str)>> {
    let body = url.strip_prefix("image-set(")?.strip_suffix(')')?;
    body.split('\n')
        .map(|o| {
            let mut it = o.splitn(3, ' ');
            let d = it.next()?.parse::<f32>().ok()?;
            let t = it.next()?;
            Some((d, (t != "*").then_some(t), it.next()?))
        })
        .collect()
}

// ---- AETHERLAYOUTREMAINDERS (LEDGER SR1299): the will-change / containment / blend stacking and containing-block facts (named tail block) ----

impl<H: Host> PaintStyle<H> {
    /// AETHERLAYOUTREMAINDERS (SR1299): the box makes a stacking context through `will-change` (css-will-change-1 §2), layout /
    /// paint containment (css-contain-2 §3.3, §3.5) or `mix-blend-mode` other than normal (css-compositing-1 §3.2): read by the
    /// painter's ONE stacking predicate beside opacity / isolation.
    pub fn stacking_hint(&self) -> bool {
        self.will_change.is_some_and(|b| b & 1 != 0) || self.blend == Some(true) || self.contain_cb == Some(true)
    }

    /// AETHERLAYOUTREMAINDERS (SR1299): the box contains fixed descendants through `will-change: transform | filter | perspective`
    /// or layout / paint containment (css-transforms-1 §2, css-contain-2 §3.3).
    pub fn cb_hint(&self) -> bool {
        self.will_change.is_some_and(|b| b & 2 != 0) || self.contain_cb == Some(true)
    }
}
