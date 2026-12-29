var out = [];
function say(s) { if (top === self) out.push(String(s)); else top.postMessage({ say: String(s) }, '*'); }
function at(f) { try { return String(f()); } catch (e) { return e.name; } }
function row(n, f) { say(n + ': ' + at(f)); }
if (top === self) addEventListener('message', function (e) { if (e.data && e.data.say !== undefined) out.push(e.data.say); });
