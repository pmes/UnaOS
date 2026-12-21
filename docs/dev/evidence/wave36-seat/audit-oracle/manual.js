// AETHERAUDITORACLECHECK (SR1285): hand ports of bodies the transpiler does not take (same page, same probe, same assert).
module.exports = {
  audit_js_shadow_style_encapsulation_host_known_defect: `async () => {
    const e = await audit_js_page("", '<div id="hs2"></div><p id="lp">light</p>', "var r2 = document.getElementById('hs2').attachShadow({ mode: 'open' }); r2.innerHTML = '<style>:host { display: block; width: 120px; } p { color: rgb(255, 0, 0); }</style><p id=\\"sp\\">shadow</p>'");
    await live_loop_frames(e, "never", 3);
    const w = (await imgalt_rect(e, "hs2"))[2];
    const colours = await audit_js_probe(e, "getComputedStyle(document.getElementById('lp')).color + '|' + getComputedStyle(r2.querySelector('#sp')).color");
    await rec_assert_eq([w, colours], [400, "rgb(0, 0, 0)|"], "", "");
  }`,
  audit_js_canvas_fill_get_image_data_paints: `async () => {
    const e = await audit_js_page("", '<canvas id="c" width="20" height="20" style="display:block"></canvas>', "var x = document.getElementById('c').getContext('2d'); x.fillStyle = 'red'; x.fillRect(0, 0, 20, 20); L('gid:' + Array.from(x.getImageData(5, 5, 1, 1).data).join('|'))");
    await rec_assert_eq(await live_loop_frames(e, "gid:255|0|0|255", 5), "gid:255|0|0|255", "", "");
    await live_loop_frames(e, "never", 3);
    await rec_assert_eq(await imgalt_px(e, 10, 10), [255, 0, 0], "the canvas paints its bitmap", "");
  }`,
  audit_js_pointer_capture: `async () => {
    const e = await audit_js_page("", '<div id="pad" style="width:100px;height:100px"></div>', "");
    await e.page.mouse.move(50, 50); await live_loop_frames(e, "never", 2);
    await js_page_eval(e, "var p = document.getElementById('pad'); p.addEventListener('pointerdown', function (e) { p.setPointerCapture(e.pointerId); L('down:' + p.hasPointerCapture(e.pointerId)); }); p.addEventListener('pointermove', function (e) { L('move:' + e.target.id); }); p.addEventListener('pointerup', function () { L('up'); }); p.addEventListener('lostpointercapture', function () { L('lost'); }); ''");
    await e.page.mouse.down(); await e.page.mouse.move(300, 250); await e.page.mouse.up();
    await rec_assert_eq(await live_loop_frames(e, "down:true,move:pad,up,lost", 20), "down:true,move:pad,up,lost", "pointer parked at (50,50) before the listeners (the engine's MouseDown has no hover move)", "");
  }`,
  audit_css_counters: `async () => {
    let spans = ''; for (let i = 1; i <= 10; i++) spans += '<span class="c" id="c' + i + '"></span> ';
    const e = await audit_css_engine("#w { counter-reset: n } .c { display: inline-block; counter-increment: n } .c::before { content: counter(n) }", '<div id="w">' + spans + '</div>');
    const a = (await imgalt_rect(e, "c1"))[2], b = (await imgalt_rect(e, "c10"))[2];
    await rec_assert(a > 0 && b > a + 3, "browser: '1' then '10' (" + a + " vs " + b + ")", "", "a > 0.0 && b > a + 3.0");
  }`,
  audit_css_cursor_pointer: `async () => {
    const e = await audit_css_engine("#c { cursor: pointer; width: 100px; height: 50px }", '<div id="c"></div>');
    await e.handle_event(Ev("MouseMove")(50, 25));
    await rec_assert_eq(await js_page_eval(e, "getComputedStyle(document.elementFromPoint(50, 25)).cursor"), "pointer", "computed cursor at the pointer (the engine reads its UI cursor)", "");
  }`,
  audit_text_shadow_offset: `async () => {
    const e = await audit_css_engine("", '<span id="s" style="font-size:40px;text-shadow:6px 0 0 rgb(255,0,0)">l</span>');
    const [l, t, w, h] = await imgalt_rect(e, "s");
    const x0 = asint(Math.max(l, 0)), x1 = Math.min(asint(l + w) + 10, 399), y0 = asint(Math.max(t, 0)), y1 = Math.min(asint(t + h), 199);
    const first = async (f) => { for (let x = x0; x < x1; x++) for (let y = y0; y < y1; y++) if (f(await imgalt_px(e, x, y))) return Some(x); return None; };
    const dark = await first((p) => p[0] < 128 && p[1] < 128 && p[2] < 128), red = await first((p) => p[0] > 200 && p[1] < 80 && p[2] < 80);
    await rec_assert(dark.some && red.some && red.v - dark.v >= 5 && red.v - dark.v <= 7, "browser: shadow 6px right (" + JSON.stringify(dark) + " / " + JSON.stringify(red) + ")", "", "matches!(...)");
  }`,
  audit_text_decoration_none_on_link: `async () => {
    async function underlined(e, id) {
      const [l, t, w, h] = await imgalt_rect(e, id);
      for (let y = asint(Math.max(t, 0)); y < Math.min(asint(t + h) + 8, 199); y++) {
        let k = 0; for (let x = asint(Math.max(l, 0)); x < Math.min(asint(l + w), 399); x++) { const p = await imgalt_px(e, x, y); if (p[2] > 150 && p[0] < 100 && p[1] < 100) k++; }
        if (k >= 0.8 * w) return true;
      }
      return false;
    }
    const e = await audit_css_engine("", '<div><a id="a" href="#x" style="font-size:20px">mmmm</a></div><div><a id="b" href="#x" style="font-size:20px;text-decoration:none">mmmm</a></div>');
    await rec_assert_eq([await underlined(e, "a"), await underlined(e, "b")], [true, false], "browser: the plain link underlined, the none link not", "");
  }`,
  audit_text_wrap_balance_known_defect: `async () => {
    const words = Array(11).fill("aaaa").join(" ");
    const e = await audit_css_engine("", '<div style="width:300px;line-height:20px;text-wrap:balance">' + words + '</div>');
    const ink = await audit_text_ink_x(e, 0, 400, 0, 20);
    await rec_assert(ink.is_some_and_(([_, r]) => r >= 265), "today: greedy (" + JSON.stringify(ink) + ")", "today: greedy ({ink:?})", "");
  }`,
  audit_css_text_overflow_ellipsis_known_defect: `async () => {
    const e = await audit_css_engine(".t { width: 100px; height: 20px; line-height: 20px; white-space: nowrap; overflow: hidden; margin-bottom: 10px }",
      '<div class="t" id="c" style="text-overflow:clip">abcdefghijklmnopqrstuvwxyz abcdefghij</div><div class="t" id="l" style="text-overflow:ellipsis">abcdefghijklmnopqrstuvwxyz abcdefghij</div>');
    await e.render_frame();
    await rec_assert_eq(await imgalt_ink(e, 101, 400, 0, 50), 0, "no ink right of the boxes", "");
    const sig = async (y0) => { const v = []; for (let y = y0; y < y0 + 20; y++) for (let x = 84; x < 100; x++) v.push(await imgalt_px(e, x, y)); return v; };
    await rec_assert_eq(await sig(0), await sig(30), "today: no ellipsis (browser: the ends differ)", "");
  }`,
};
