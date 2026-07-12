//! # frontend — The tug chat UI (single-page HTML + CSS + JS)
//!
//! The entire frontend is a **single HTML page** served at `/`.
//! Fully responsive — works on phones, tablets, laptops, and ultrawide monitors.
//!
//! ## Design
//!
//! * Dark-first with light mode toggle
//! * Color-coded usernames (hash-based, 12 hues)
//! * Relative timestamps with exact time on hover
//! * Browser notification API (no audio)
//! * Auto-scroll with unread indicator when scrolled up
//! * Sidebar with user list, collapsible on mobile
//! * Max-width container for huge screens

/// Return the full HTML page as a string.
pub fn html() -> String {
    r##"<!DOCTYPE html>
<html lang="en" data-theme="dark">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1,maximum-scale=1,user-scalable=no">
<title>tug</title>
<style>
/* ─── Tokens ──────────────────────────────────────────────── */
:root{
  --bg0:#0d1117;--bg1:#161b22;--bg2:#21262d;--bg3:#30363d;
  --tx0:#e6edf3;--tx1:#8b949e;--tx2:#484f58;
  --ac:#58a6ff;--ac2:#1f6feb33;
  --err:#f85149;--err2:#f8514933;
  --ok:#3fb950;--ok2:#3fb95033;
  --me:#1f6feb22;--other:#21262d;
  --r:10px;--rs:6px;--tr:0.2s ease;
  --font:-apple-system,BlinkMacSystemFont,'Segoe UI',Helvetica,Arial,sans-serif;
  --mono:'SF Mono','Cascadia Code','Fira Code',monospace;
  --sb:8px;
  --sidebar-w:220px;
}
[data-theme="light"]{
  --bg0:#fff;--bg1:#f6f8fa;--bg2:#eaeef2;--bg3:#d0d7de;
  --tx0:#1f2328;--tx1:#656d76;--tx2:#8b949e;
  --ac:#0969da;--ac2:#0969da22;
  --err:#cf222e;--err2:#cf222e22;
  --ok:#1a7f37;--ok2:#1a7f3722;
  --me:#0969da15;--other:#f6f8fa;
}

/* ─── Reset ───────────────────────────────────────────────── */
*,*::before,*::after{box-sizing:border-box;margin:0;padding:0}
html,body{height:100%;font-family:var(--font);background:var(--bg0);color:var(--tx0);font-size:14px;line-height:1.5;overflow:hidden;transition:background var(--tr),color var(--tr)}

/* ─── App shell ───────────────────────────────────────────── */
#app{display:flex;flex-direction:column;height:100vh;height:100dvh}

/* ─── Header ──────────────────────────────────────────────── */
#header{display:flex;align-items:center;gap:10px;padding:8px 14px;background:var(--bg1);border-bottom:1px solid var(--bg3);flex-shrink:0;z-index:20;min-height:48px}
#header .logo{height:28px;width:28px;border-radius:6px;object-fit:contain;flex-shrink:0}
#header h1{font-size:15px;font-weight:700;letter-spacing:-.3px;white-space:nowrap}
#header h1 span{color:var(--ac);font-family:var(--mono)}
#header .spacer{flex:1}
#stats-bar{font-size:11px;color:var(--tx2);font-family:var(--mono);white-space:nowrap}
.hdr-btns{display:flex;gap:3px}
.hdr-btn{background:var(--bg2);border:1px solid var(--bg3);color:var(--tx1);padding:5px 8px;border-radius:var(--rs);cursor:pointer;font-size:12px;transition:all var(--tr);display:flex;align-items:center;gap:3px;line-height:1}
.hdr-btn:hover{background:var(--bg3);color:var(--tx0)}
.hdr-btn.active{color:var(--ac);border-color:var(--ac)}

/* ─── Main layout ─────────────────────────────────────────── */
#main{display:flex;flex:1;overflow:hidden;position:relative}

/* ─── Sidebar ─────────────────────────────────────────────── */
#sidebar{width:var(--sidebar-w);background:var(--bg1);border-right:1px solid var(--bg3);display:flex;flex-direction:column;flex-shrink:0;overflow:hidden;transition:transform .25s ease}
.sidebar-section{padding:12px;flex:1;overflow-y:auto}
.sidebar-section h3{font-size:10px;text-transform:uppercase;letter-spacing:.8px;color:var(--tx2);margin-bottom:8px;font-weight:600}
.user-list{list-style:none}
.user-item{display:flex;align-items:center;gap:8px;padding:4px 6px;border-radius:var(--rs);font-size:13px;transition:background var(--tr)}
.user-item:hover{background:var(--bg2)}
.user-dot{width:8px;height:8px;border-radius:50%;flex-shrink:0}
.user-name{overflow:hidden;text-overflow:ellipsis;white-space:nowrap;font-weight:500}
.user-ip{margin-left:auto;font-size:10px;color:var(--tx2);font-family:var(--mono)}

/* ─── Sidebar overlay (mobile) ────────────────────────────── */
#sidebar-backdrop{display:none;position:fixed;inset:0;background:rgba(0,0,0,.45);z-index:15}
#sidebar-backdrop.show{display:block}

/* ─── Chat area ───────────────────────────────────────────── */
#chat-area{flex:1;display:flex;flex-direction:column;overflow:hidden;min-width:0}
#messages{flex:1;overflow-y:auto;padding:12px 14px;display:flex;flex-direction:column;gap:6px;scroll-behavior:smooth;-webkit-overflow-scrolling:touch}
#messages::-webkit-scrollbar{width:var(--sb)}
#messages::-webkit-scrollbar-track{background:transparent}
#messages::-webkit-scrollbar-thumb{background:var(--bg3);border-radius:calc(var(--sb)/2)}

/* ─── Messages ────────────────────────────────────────────── */
.msg{max-width:75%;padding:8px 12px;border-radius:var(--r);position:relative;animation:msgIn .2s ease;word-wrap:break-word;overflow-wrap:break-word}
@keyframes msgIn{from{opacity:0;transform:translateY(6px)}to{opacity:1;transform:translateY(0)}}
.msg-me{align-self:flex-end;background:var(--me);border:1px solid var(--ac2)}
.msg-other{align-self:flex-start;background:var(--other);border:1px solid var(--bg3)}
.msg-system{align-self:center;background:transparent;color:var(--tx2);font-size:12px;font-style:italic;padding:4px 12px;text-align:center;max-width:90%}
.msg-header{display:flex;align-items:baseline;gap:8px;margin-bottom:2px}
.msg-username{font-weight:700;font-size:13px}
.msg-time{font-size:10px;color:var(--tx2);font-family:var(--mono);cursor:default}
.msg-text{font-size:14px;line-height:1.5;white-space:pre-wrap}
.msg-text code{background:var(--bg2);padding:1px 5px;border-radius:3px;font-family:var(--mono);font-size:13px}

/* ─── Input ───────────────────────────────────────────────── */
#input-area{padding:10px 14px;background:var(--bg1);border-top:1px solid var(--bg3);display:flex;gap:8px;align-items:flex-end;flex-shrink:0}
#msg-input{flex:1;background:var(--bg2);border:1px solid var(--bg3);color:var(--tx0);padding:10px 14px;border-radius:var(--r);font-size:16px;font-family:var(--font);resize:none;outline:none;max-height:120px;min-height:42px;line-height:1.5;transition:border-color var(--tr);-webkit-appearance:none;border-radius:var(--r)}
#msg-input:focus{border-color:var(--ac)}
#msg-input::placeholder{color:var(--tx2)}
#send-btn{background:var(--ac);color:#fff;border:none;width:42px;height:42px;border-radius:var(--r);cursor:pointer;font-size:18px;display:flex;align-items:center;justify-content:center;flex-shrink:0;transition:opacity var(--tr),transform .1s}
#send-btn:hover{opacity:.85}
#send-btn:active{transform:scale(.95)}

/* ─── Register modal ──────────────────────────────────────── */
#register-overlay{position:fixed;inset:0;background:rgba(0,0,0,.6);display:flex;align-items:center;justify-content:center;z-index:100;backdrop-filter:blur(4px);-webkit-backdrop-filter:blur(4px);padding:16px}
#register-modal{background:var(--bg1);border:1px solid var(--bg3);border-radius:16px;padding:28px 24px;width:100%;max-width:360px;box-shadow:0 8px 32px rgba(0,0,0,.3)}
#register-modal h2{font-size:20px;margin-bottom:4px}
#register-modal p{color:var(--tx1);font-size:13px;margin-bottom:18px}
#register-modal input{width:100%;background:var(--bg2);border:1px solid var(--bg3);color:var(--tx0);padding:10px 14px;border-radius:var(--r);font-size:16px;outline:none;margin-bottom:14px;transition:border-color var(--tr);-webkit-appearance:none}
#register-modal input:focus{border-color:var(--ac)}
#register-modal button{width:100%;background:var(--ac);color:#fff;border:none;padding:10px;border-radius:var(--r);font-size:15px;font-weight:600;cursor:pointer;transition:opacity var(--tr)}
#register-modal button:hover{opacity:.85}
.register-error{color:var(--err);font-size:12px;margin-top:-8px;margin-bottom:10px;display:none}

/* ─── Empty state ─────────────────────────────────────────── */
.empty-state{display:flex;flex-direction:column;align-items:center;justify-content:center;flex:1;color:var(--tx2);gap:8px}
.empty-state .icon{font-size:48px;opacity:.3}

/* ─── Unread dot ──────────────────────────────────────────── */
#notif-dot{display:none;position:fixed;top:14px;right:14px;width:10px;height:10px;background:var(--ac);border-radius:50%;z-index:50;animation:pulse 1.5s infinite}
@keyframes pulse{0%,100%{box-shadow:0 0 0 0 var(--ac2)}50%{box-shadow:0 0 0 8px transparent}}

/* ═══════════════════════════════════════════════════════════
   RESPONSIVE
   ═══════════════════════════════════════════════════════════ */

/* ── Mobile (<640px) ──────────────────────────────────────── */
@media(max-width:639px){
  #sidebar{
    position:fixed;top:48px;left:0;bottom:0;z-index:18;
    transform:translateX(-100%);
    box-shadow:4px 0 24px rgba(0,0,0,.3);
  }
  #sidebar.open{transform:translateX(0)}
  .msg{max-width:88%}
  #header{padding:8px 10px;gap:6px}
  #header h1{font-size:14px}
  #stats-bar{display:none}
  .hdr-btn span{display:none}
  #input-area{padding:8px 10px;gap:6px}
  #msg-input{font-size:16px;padding:9px 12px;min-height:38px}
  #send-btn{width:38px;height:38px;font-size:16px}
}

/* ── Tablet (640-1023px) ─────────────────────────────────── */
@media(min-width:640px) and (max-width:1023px){
  #sidebar{width:180px}
  .msg{max-width:80%}
}

/* ── Large screens (1024-1439px) ──────────────────────────── */
@media(min-width:1024px){
  #sidebar{width:var(--sidebar-w)}
}

/* ── Ultrawide / 4K (1440px+) ─────────────────────────────── */
@media(min-width:1440px){
  #app{max-width:1200px;margin:0 auto}
  #sidebar{width:260px}
  .msg{max-width:70%}
  #messages{padding:16px 24px}
}

/* ── Tiny phones (<380px) ────────────────────────────────── */
@media(max-width:379px){
  #header h1{font-size:13px}
  .hdr-btns{gap:2px}
  .hdr-btn{padding:5px 6px}
  #msg-input{padding:8px 10px;font-size:15px}
  .msg{max-width:92%;padding:6px 10px}
  .msg-username{font-size:12px}
  .msg-text{font-size:13px}
}

/* ── Safe area for notched phones ─────────────────────────── */
@supports(padding:max(0px)){
  #input-area{padding-bottom:calc(10px + env(safe-area-inset-bottom))}
  #header{padding-top:calc(8px + env(safe-area-inset-top))}
}
</style>
</head>
<body>
<div id="app">
  <div id="header">
    <img src="/logo.png" alt="" class="logo">
    <h1><span>tug</span></h1>
    <div class="spacer"></div>
    <span id="stats-bar">--</span>
    <div class="hdr-btns">
      <button class="hdr-btn" id="btn-users" title="Toggle users" style="display:none">&#x1F465;</button>
      <button class="hdr-btn" id="btn-export" title="Export chat">&#x1F4E5;</button>
      <button class="hdr-btn" id="btn-notif" title="Desktop notifications" style="opacity:.4">&#x1F514;</button>
      <button class="hdr-btn" id="btn-theme" title="Toggle theme">&#x1F319;</button>
    </div>
  </div>

  <div id="main">
    <div id="sidebar-backdrop"></div>
    <div id="sidebar">
      <div class="sidebar-section">
        <h3>&#x1F465; Online Users</h3>
        <ul class="user-list" id="user-list"></ul>
      </div>
    </div>

    <div id="chat-area">
      <div id="messages"></div>
      <div id="input-area">
        <textarea id="msg-input" rows="1" placeholder="Type a message..." autocomplete="off"></textarea>
        <button id="send-btn">&#x27A4;</button>
      </div>
    </div>
  </div>
</div>

<div id="notif-dot"></div>

<div id="register-overlay">
  <div id="register-modal">
    <h2>Welcome to <span style="color:var(--ac);font-family:var(--mono)">tug</span></h2>
    <p>Pick a name. Your IP is your identity here.</p>
    <input type="text" id="reg-username" placeholder="username" maxlength="32" autofocus autocomplete="off">
    <div class="register-error" id="reg-error"></div>
    <button id="reg-btn">Start Chatting</button>
  </div>
</div>

<script>
// ─── State ──────────────────────────────────────────────────
let myIp='', myUsername='', lastMsgId=-1, notifEnabled=false, isBanned=false;

// ─── Sidebar toggle (mobile) ────────────────────────────────
const sidebar = document.getElementById('sidebar');
const backdrop = document.getElementById('sidebar-backdrop');
const btnUsers = document.getElementById('btn-users');
function openSidebar(){ sidebar.classList.add('open'); backdrop.classList.add('show'); }
function closeSidebar(){ sidebar.classList.remove('open'); backdrop.classList.remove('show'); }
backdrop.onclick = closeSidebar;
btnUsers.onclick = function(){ sidebar.classList.contains('open') ? closeSidebar() : openSidebar(); };
// Show toggle btn only on mobile
function checkMobile(){ btnUsers.style.display = window.innerWidth < 640 ? 'flex' : 'none'; }
checkMobile();
window.addEventListener('resize', checkMobile);

// ─── Browser notifications ──────────────────────────────────
function notify(username, text) {
  if (!notifEnabled) return;
  try {
    if (Notification.permission === 'granted') {
      new Notification('tug \u2014 ' + username, { body: text });
    } else if (Notification.permission !== 'denied') {
      Notification.requestPermission().then(p => {
        if (p === 'granted') new Notification('tug \u2014 ' + username, { body: text });
      });
    }
  } catch(e) {}
}

// ─── Username color ─────────────────────────────────────────
const HUES=[0,25,45,120,160,195,220,260,280,310,340,15];
function nameColor(n){let h=0;for(let i=0;i<n.length;i++)h=(h*31+n.charCodeAt(i))|0;return`hsl(${HUES[Math.abs(h)%HUES.length]},70%,65%)`}

// ─── Relative time ──────────────────────────────────────────
function relTime(s){const d=Math.floor((Date.now()-new Date(s))/1000);if(d<5)return'just now';if(d<60)return d+'s ago';if(d<3600)return Math.floor(d/60)+'m ago';if(d<86400)return Math.floor(d/3600)+'h ago';if(d<604800)return Math.floor(d/86400)+'d ago';return new Date(s).toLocaleDateString()}
function esc(s){const d=document.createElement('div');d.textContent=s;return d.innerHTML}

// ─── API ────────────────────────────────────────────────────
async function api(method, path, body) {
  const o = { method, headers: {} };
  if (body) { o.headers['Content-Type'] = 'application/json'; o.body = JSON.stringify(body); }
  const r = await fetch(path, o);
  const t = await r.text();
  try { return JSON.parse(t); } catch(e) { return { error: t }; }
}

// ─── Render messages ────────────────────────────────────────
function renderMsgs(msgs) {
  const c = document.getElementById('messages');
  const atBot = c.scrollHeight - c.scrollTop - c.clientHeight < 60;
  msgs.forEach(m => {
    if (m.id <= lastMsgId) return;
    lastMsgId = m.id;
    const div = document.createElement('div');
    div.className = 'msg ' + (m.ip === myIp ? 'msg-me' : 'msg-other');
    div.innerHTML = `<div class="msg-header"><span class="msg-username" style="color:${nameColor(m.username)}">${esc(m.username)}</span><span class="msg-time" title="${esc(m.time)}">${relTime(m.time)}</span></div><div class="msg-text">${esc(m.text)}</div>`;
    c.appendChild(div);
  });
  if (atBot || msgs.some(m => m.ip === myIp)) c.scrollTop = c.scrollHeight;
}

async function loadMsgs() {
  const msgs = await api('GET', '/api/messages');
  if (Array.isArray(msgs)) {
    renderMsgs(msgs);
    if (!msgs.length) document.getElementById('messages').innerHTML = '<div class="empty-state"><div class="icon">&#x1F4AC;</div><div class="label">No messages yet. Say something!</div></div>';
  }
}

async function pollMsgs() {
  if (isBanned) return;
  const msgs = await api('GET', '/api/messages?after=' + lastMsgId);
  if (Array.isArray(msgs) && msgs.length) {
    const c = document.getElementById('messages');
    const empty = c.querySelector('.empty-state'); if (empty) empty.remove();
    const atBot = c.scrollHeight - c.scrollTop - c.clientHeight < 60;
    renderMsgs(msgs);
    const others = msgs.filter(m => m.ip !== myIp);
    if (others.length) {
      const last = others[others.length - 1];
      notify(last.username, last.text);
      if (!atBot) document.getElementById('notif-dot').style.display = 'block';
    }
  }
}

async function sendMsg() {
  const inp = document.getElementById('msg-input');
  const t = inp.value.trim();
  if (!t || isBanned) return;
  inp.value = ''; inp.style.height = 'auto';
  closeSidebar();
  await api('POST', '/api/messages', { text: t });
  await pollMsgs();
}

// ─── Load users ─────────────────────────────────────────────
async function loadUsers() {
  const u = await api('GET', '/api/users');
  const list = document.getElementById('user-list');
  if (typeof u === 'object' && u !== null) {
    list.innerHTML = '';
    const e = Object.entries(u);
    if (!e.length) { list.innerHTML = '<li style="color:var(--tx2);font-size:12px">No users yet</li>'; return; }
    e.sort((a,b) => a[1].localeCompare(b[1]));
    e.forEach(([ip, name]) => {
      const li = document.createElement('li'); li.className = 'user-item';
      li.innerHTML = `<span class="user-dot" style="background:${nameColor(name)}"></span><span class="user-name">${esc(name)}</span><span class="user-ip">${ip===myIp?'you':ip}</span>`;
      list.appendChild(li);
    });
  }
}

// ─── Stats ──────────────────────────────────────────────────
async function loadStats() {
  const s = await api('GET', '/api/stats');
  if (s && typeof s === 'object') document.getElementById('stats-bar').textContent = `${s.users||0} users \u00B7 ${s.messages||0} msgs`;
}

// ─── Register ───────────────────────────────────────────────
async function register() {
  const inp = document.getElementById('reg-username');
  const err = document.getElementById('reg-error');
  const name = inp.value.trim();
  if (!name) { err.textContent = 'Pick a name first'; err.style.display = 'block'; return; }
  const r = await api('POST', '/api/users/register', { username: name });
  if (r.ok) { myUsername = r.username; document.getElementById('register-overlay').style.display = 'none'; loadUsers(); }
  else { err.textContent = r.error || 'Registration failed'; err.style.display = 'block'; }
}

// ─── Init ───────────────────────────────────────────────────
async function init() {
  const me = await api('GET', '/api/whoami');
  if (me.error) { document.getElementById('messages').innerHTML = `<div class="empty-state"><div class="icon">&#x26A0;&#xFE0F;</div><div class="label">${esc(me.error||'Cannot connect')}</div></div>`; return; }
  myIp = me.ip; myUsername = me.username; isBanned = me.banned;
  if (isBanned) { document.getElementById('register-overlay').innerHTML = '<div id="register-modal"><h2 style="color:var(--err)">&#x1F6AB; Banned</h2><p>You have been banned from this server.</p></div>'; return; }
  if (myUsername) document.getElementById('register-overlay').style.display = 'none';
  if (myUsername) document.getElementById('reg-username').value = myUsername;

  loadMsgs(); loadUsers(); loadStats();
  setInterval(pollMsgs, 1500);
  setInterval(() => { loadUsers(); loadStats(); }, 5000);

  document.getElementById('send-btn').onclick = sendMsg;
  const msgInput = document.getElementById('msg-input');
  msgInput.onkeydown = e => { if (e.key === 'Enter' && !e.shiftKey) { e.preventDefault(); sendMsg(); } };
  msgInput.oninput = function() { this.style.height = 'auto'; this.style.height = Math.min(this.scrollHeight, 120) + 'px'; };

  document.getElementById('reg-btn').onclick = register;
  document.getElementById('reg-username').onkeydown = e => { if (e.key === 'Enter') register(); };

  document.getElementById('btn-theme').onclick = function() {
    const h = document.documentElement;
    const dark = h.dataset.theme === 'dark';
    h.dataset.theme = dark ? 'light' : 'dark';
    this.textContent = dark ? '\u2600\uFE0F' : '\uD83C\uDF19';
  };

  document.getElementById('btn-notif').onclick = function() {
    if (!notifEnabled && typeof Notification !== 'undefined') {
      Notification.requestPermission().then(p => { notifEnabled = p === 'granted'; this.classList.toggle('active', notifEnabled); this.style.opacity = notifEnabled ? '1' : '.4'; });
    } else { notifEnabled = false; this.classList.remove('active'); this.style.opacity = '.4'; }
  };

  document.getElementById('btn-export').onclick = async function() {
    const msgs = await api('GET', '/api/messages');
    const blob = new Blob([JSON.stringify(msgs, null, 2)], { type: 'application/json' });
    const a = document.createElement('a'); a.href = URL.createObjectURL(blob); a.download = 'tug-chat.json'; a.click(); URL.revokeObjectURL(a.href);
  };

  const mc = document.getElementById('messages');
  mc.addEventListener('scroll', function() { if (this.scrollHeight - this.scrollTop - this.clientHeight < 60) document.getElementById('notif-dot').style.display = 'none'; });

  msgInput.focus();
}
init();
</script>
</body>
</html>"##.to_string()
}

/// 64x64 logo as PNG bytes (embedded so the binary is self-contained).
pub fn logo_png() -> &'static [u8] {
    // This is the user's logo, resized to 64x64, ~4.3 KB.
    // Base64-encoded in the source, decoded at compile time... actually
    // we just store raw bytes to keep it simple and fast at runtime.
    // The logo is served at /logo.png by the frontend server.
    include_bytes!("../../upload/logo.png")
}