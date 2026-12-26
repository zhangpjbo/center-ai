'use strict';
/* 页面布局与交互视图。身份、业务数据及状态修改由 api.js / boot.js 接入后端。 */

const $ = (s, el = document) => el.querySelector(s);
const h = v => String(v ?? '').replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
const sum = (a, f) => a.reduce((s, x) => s + f(x), 0);
const avg = (a, f) => a.length ? sum(a, f) / a.length : 0;
const money = v => (v < 0 ? '−$' : '$') + Math.abs(v).toLocaleString('en-US', { minimumFractionDigits: 2, maximumFractionDigits: 2 });
const cost4 = v => Number.isFinite(v) ? (v<0?'−$':'$')+Math.abs(v).toFixed(6) : '—';
const tok = n => !n ? '—' : n >= 1e6 ? (n / 1e6).toFixed(2) + 'M' : n >= 1e3 ? (n / 1e3).toFixed(1) + 'K' : String(n);
const dur = s => !s ? '—' : s < 1 ? Math.round(s * 1000) + ' ms' : s.toFixed(1) + ' s';
const signed = (v, digits, unit) => (v > 0 ? '+' : v < 0 ? '−' : '') + Math.abs(v).toFixed(digits) + unit;
const keyMask = (k, sep = '••••••••') => {
  if (!k) return '';
  const p = k.prefix || '', t = k.tail || '';
  return p || t ? `${p}${sep}${t}` : sep;
};
const BASE = location.origin;
/* 热力图用的单色阶（云控制台靛蓝）：浅色主题 100→600，深色主题 300→700 */
const HEAT = {
  light: ['#e0e7ff', '#c7d2fe', '#a5b4fc', '#818cf8', '#6366f1', '#4f46e5', '#4338ca', '#3730a3'],
  dark: ['#312e81', '#3730a3', '#4338ca', '#4f46e5', '#6366f1', '#818cf8', '#a5b4fc', '#c7d2fe'],
};
const MY_SHARE = 1; // 当前数据已由后端按实际身份过滤。

const ICON = {
  alert: '<path d="M12 3.5 2.5 20h19L12 3.5Z"/><path d="M12 10v4.5M12 17.2h.01"/>',
  shield: '<path d="M12 3 4.5 6v5.5c0 4.5 3.2 8 7.5 9.5 4.3-1.5 7.5-5 7.5-9.5V6L12 3Z"/><path d="m9 12 2.2 2.2L15 10.5"/>',
  layers: '<path d="m12 3 9 5-9 5-9-5 9-5Z"/><path d="m3 13 9 5 9-5"/>',
  image: '<rect x="3" y="4" width="18" height="16" rx="2"/><circle cx="9" cy="10" r="1.6"/><path d="m4 18 5.5-5 4 3.5 2.5-2 4 3.5"/>',
  calendar: '<rect x="3" y="5" width="18" height="16" rx="2"/><path d="M3 10h18M8 3v4M16 3v4"/>',
  clock: '<circle cx="12" cy="12" r="9"/><path d="M12 7.5V12l3 2"/>',
  play: '<path d="M7 4.5 19 12 7 19.5Z"/>',
  megaphone: '<path d="M4 10v4h3l6 4V6L7 10H4Z"/><path d="M16.5 9.5a3.5 3.5 0 0 1 0 5"/>',
  link: '<path d="m9 15 6-6M10.5 6.5 12 5a4.2 4.2 0 0 1 6 6l-1.5 1.5M13.5 17.5 12 19a4.2 4.2 0 0 1-6-6l1.5-1.5"/>',
  refresh: '<path d="M20 11a8 8 0 1 0-2.3 5.7M20 5v6h-6"/>',
  chart: '<path d="M4 20V10M10 20V4M16 20v-7M22 20H2"/>',
  relay: '<path d="M3 12h5M16 12h5M18 9l3 3-3 3"/><circle cx="12" cy="12" r="3.5"/>',
  grid: '<rect x="3" y="3" width="7" height="9" rx="1"/><rect x="14" y="3" width="7" height="5" rx="1"/><rect x="14" y="12" width="7" height="9" rx="1"/><rect x="3" y="16" width="7" height="5" rx="1"/>',
  server: '<rect x="3" y="4" width="18" height="7" rx="2"/><rect x="3" y="13" width="18" height="7" rx="2"/><path d="M7 7.5h.01M7 16.5h.01"/>',
  route: '<circle cx="6" cy="6" r="2.5"/><circle cx="18" cy="6" r="2.5"/><circle cx="12" cy="18" r="2.5"/><path d="M6 8.5V10a3 3 0 0 0 3 3h6a3 3 0 0 0 3-3V8.5M12 13v2.5"/>',
  users: '<circle cx="9" cy="8" r="3.5"/><path d="M2.5 20a6.5 6.5 0 0 1 13 0M16 4.6a3.5 3.5 0 0 1 0 6.8M18.5 14.2a6.5 6.5 0 0 1 3 5.8"/>',
  key: '<circle cx="8" cy="15" r="4.5"/><path d="M11.2 11.8 20 3M16.5 6.5l3 3M14 9l2 2"/>',
  list: '<path d="M8 6h13M8 12h13M8 18h13M3.5 6h.01M3.5 12h.01M3.5 18h.01"/>',
  ticket: '<path d="M3 9V6a1 1 0 0 1 1-1h16a1 1 0 0 1 1 1v3a3 3 0 0 0 0 6v3a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1v-3a3 3 0 0 0 0-6Z"/><path d="M14 5v2M14 11v2M14 17v2"/>',
  sliders: '<path d="M4 6h10M18 6h2M4 12h4M12 12h8M4 18h12"/><circle cx="16" cy="6" r="2"/><circle cx="10" cy="12" r="2"/><circle cx="18" cy="18" r="2"/>',
  wallet: '<path d="M3 7a2 2 0 0 1 2-2h13v4"/><path d="M3 7v10a2 2 0 0 0 2 2h15a1 1 0 0 0 1-1v-8a1 1 0 0 0-1-1H5a2 2 0 0 1-2-2Z"/><path d="M16.5 14h.01"/>',
  terminal: '<rect x="3" y="4" width="18" height="16" rx="2"/><path d="m7 9 3 3-3 3M13 15h4"/>',
  search: '<circle cx="11" cy="11" r="6.5"/><path d="m20 20-4.2-4.2"/>',
  plus: '<path d="M12 5v14M5 12h14"/>',
  x: '<path d="M6 6l12 12M18 6 6 18"/>',
  copy: '<rect x="9" y="9" width="11" height="11" rx="2"/><path d="M5 15V6a2 2 0 0 1 2-2h9"/>',
  check: '<path d="m5 12.5 4.5 4.5L19 7.5"/>',
  sun: '<circle cx="12" cy="12" r="4"/><path d="M12 2.5v2M12 19.5v2M2.5 12h2M19.5 12h2M5.3 5.3l1.4 1.4M17.3 17.3l1.4 1.4M5.3 18.7l1.4-1.4M17.3 6.7l1.4-1.4"/>',
  moon: '<path d="M20 14.5A8.5 8.5 0 0 1 9.5 4a8.5 8.5 0 1 0 10.5 10.5Z"/>',
  drop: '<path d="M12 3.5 6.5 10a7 7 0 1 0 11 0Z"/>',
  chev: '<path d="m9 6 6 6-6 6"/>',
  down: '<path d="M12 5v14M6 13l6 6 6-6"/>',
  zap: '<path d="M13 3 5 13.5h6L10 21l8-10.5h-6Z"/>',
  info: '<circle cx="12" cy="12" r="9"/><path d="M12 11v5M12 8h.01"/>',
  menu: '<path d="M4 6h16M4 12h16M4 18h16"/>',
};
const ic = (n, s = 16) => `<svg class="ic" width="${s}" height="${s}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${ICON[n]}</svg>`;
/* 状态同时用形状区分，不只靠颜色 */
const ST_IC = {
  good: '<svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true"><circle cx="5" cy="5" r="4" fill="currentColor"/></svg>',
  warning: '<svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true"><path d="M5 .8 9.6 9H.4Z" fill="currentColor"/></svg>',
  critical: '<svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true"><rect x="1.2" y="1.2" width="7.6" height="7.6" rx="1" fill="currentColor"/></svg>',
  off: '<svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true"><circle cx="5" cy="5" r="3.3" fill="none" stroke="currentColor" stroke-width="1.5"/></svg>',
};
const st = (kind, text) => `<span class="st st-${kind}">${ST_IC[kind]}${h(text)}</span>`;
const CH_ST = { unknown: ['off', '待探测'], error: ['critical', '探测失败'], ok: ['good', '正常'], degraded: ['warning', '不稳定'], cooldown: ['warning', '冷却中'], down: ['critical', '异常'], off: ['off', '已停用'], sched: ['off', '限时停用'] };
const chUnhealthy = status => ['error', 'degraded', 'cooldown', 'down'].includes(status);
const SCHED_DAYS = { all: '每天', work: '周一到周五', weekend: '周末' };
/* 限时渠道的下一步动作：开着的时候说几点停，停着的时候说几点开 */
function schedHint(c){
  const sc=c.sched;if(!sc?.on||!c.enabled)return '';
  const zone=sc.timezone||'Asia/Shanghai';
  if(schedOpen(c))return sc.to+' 自动停用（'+zone+'）';
  const now=new Date(),local=new Date(now.toLocaleString('en-US',{timeZone:zone})),[hour,minute]=sc.from.split(':').map(Number),offset=zone==='UTC'?0:8;
  for(let i=0;i<8;i++){const candidate=new Date(Date.UTC(local.getFullYear(),local.getMonth(),local.getDate()+i,hour-offset,minute));if(candidate>now&&schedOpenAt(c,new Date(+candidate+60000)))return (i===0?'今天':i===1?'明天':'周'+'日一二三四五六'[new Date(local.getFullYear(),local.getMonth(),local.getDate()+i).getDay()])+' '+sc.from+' 自动启用（'+zone+'）';}
  return '';
}

const chSt = c => st(...(CH_ST[chStatus(c)] || CH_ST.unknown));
/* 渠道列表「状态」下的第二行：限时渠道不管开没开都显示一行，开关时行高不变 */
const chSchedLine = c => schedHint(c) || (c.sched && c.sched.on ? `限时 ${c.sched.from}–${c.sched.to}` : '');
const logSt = L => L.status === 'uncertain'
  ? (L.raw.reviewed_at
      ? st('off', '结算已核查')
      : L.cost === 0 && L.usageSourceCode === 'undelivered'
        ? st('off', '未送达 · $0')
        : st('warning', '结算待核查'))
  : L.status === 'cancelled'
    ? st('off', '已取消')
    : L.kind === 'pending'
      ? st('off', '处理中')
      : L.kind === 'ok'
        ? st('good', '成功')
        : L.kind === 'retried'
          ? st('warning', '重试后成功')
          : st('critical', '失败 ' + L.code);
const streamLabel = stream => stream === true ? '流式' : stream === false ? '非流式' : '未记录';
const logClient = l => l.client && l.client !== 'unknown' ? l.client : (l.ua || '未记录');
const logRegion = l => l.region || (l.ip ? (l.geoPending ? '归属地查询中…' : D.settings.site?.geo === false ? '归属地查询已关闭' : '归属地暂不可用') : '');
const reviewReason = reason => ({reservation_exceeded:'上游用量超过预留金额',unpriceable_usage:'上游用量无法按快照定价',client_disconnected:'客户端断开',upstream_timeout:'上游超时',upstream_rejected:'上游拒绝请求',invalid_upstream_response:'上游响应无效',process_restarted:'进程重启',missing_or_invalid_final_usage:'最终用量缺失或无效',insufficient_evidence:'结算证据不足'})[reason] || reason || '未记录';
const sw = (on, act, attrs, label) => `<button class="switch" role="switch" aria-checked="${!!on}" aria-label="${h(label)}" data-act="${act}" ${attrs}></button>`;
const seg = (act, k, cur, opts, cls = '') => `<div class="seg ${cls}" role="group">${opts.map(([v, t]) => `<button type="button" data-act="${act}" data-k="${k}" data-v="${h(v)}" class="${String(v) === String(cur) ? 'on' : ''}" aria-pressed="${String(v) === String(cur)}">${boldSafe(t)}</button>`).join('')}</div>`;
/* 选中时变粗体会变宽：纯文字的标签预留粗体宽度（见 .bw） */
const boldSafe = t => /<[a-z/!]/i.test(String(t)) ? t : `<span class="bw" data-t="${h(t)}">${h(t)}</span>`;
/* 忙碌状态的按钮文字：空闲和忙碌两种写法叠在一起，按钮宽度不变（见 .bl） */
const busyLbl = (busy, idle, busyText) => `<span class="bl"><span${busy ? ' class="off"' : ''}>${idle}</span><span${busy ? '' : ' class="off"'}><span class="spin"></span>${busyText}</span></span>`;
/* 列宽保护：内容在几种状态之间切换的格子，给一个能装下最长状态的最小宽度 */
const fw = (html, w, tag = 'div') => `<${tag} class="fw" style="--fw:${w}px">${html}</${tag}>`;
const search = (k, ph) => `<div class="search">${ic('search', 15)}<input class="inp" type="search" data-q="${k}" value="${h(S[k])}" placeholder="${h(ph)}" aria-label="${h(ph)}"></div>`;

/* ---------- 状态 ---------- */
const NAV = {
  admin: [
    ['', [['overview', '概览', 'grid'], ['logs', '调用日志', 'list'], ['stats', '统计分析', 'chart']]],
    ['上游', [['channels', '渠道', 'server'], ['models', '模型与路由', 'route'], ['proxies', '代理', 'link']]],
    ['计费与访问', [['groups', '定价分组', 'layers'], ['users', '用户', 'users'], ['keys', '密钥', 'key'], ['codes', '兑换码', 'ticket'], ['ann', '公告', 'megaphone']]],
    ['安全', [['guard', '防破限', 'shield']]],
    ['系统', [['play', '调试台', 'play'], ['tasks', '定时任务', 'clock'], ['errors', '错误提示', 'alert'], ['look', '外观', 'image'], ['settings', '设置', 'sliders']]],
  ],
  user: [
    ['', [['usage', '概览', 'grid'], ['keys', '我的密钥', 'key'], ['models', '模型', 'route'], ['logs', '调用日志', 'list'], ['wallet', '我的钱包', 'wallet'], ['setup', '接入指南', 'terminal'], ['play', '调试台', 'play'], ['ann', '公告', 'megaphone'], ['look', '外观', 'image']]],
  ],
};
const DEFAULT_SITE_NAME = 'CenterAI';
const S = {
  role: 'admin', page: 'overview', range: 30, view: 'chart', mhView: 'chart',
  chFilter: 'all', chQuery: '', model: '', routeEditModel: '', routeEdit: null, routeDirty: false, onboard: null, userQuery: '', keyQuery: '',
  logFilter: 'all', logStream: 'all', logQuery: '', logLimit: 30, logAutoRefresh: false, logRefreshing: false, logUpdatedAt: 0, logBodyView: 'chat', cfgTab: 'claude', cfgKey: '',
  styleOpen: false, navOpen: false, ov: null, draft: null, draftBaseline: null, testing: new Set(), redeemErr: '',
  sw: { register: false, body: false, alertDown: true, alertBalance: true, streamGuard: true, fallback: true, logIp: true, geo: true, userLook: true, walletMail: false },
  modelQuery: '', chModelFilter: 'all', modelListQuery: '', modelListFilter: 'all', walletType: 'all', payAmt: '20', payBy: '', errCode: '429', errSample: '',
  sched: { sticky: true, stickyMin: 30, noSession: 'user-model', cacheSwap: 'key-first', pick: 'weight', failN: 2 }, umodel: '', playClient: 'auto', playUA: '', playHeaders: '', playStream: 'on', guardTab: 'prompt', pg: {}, siteName: DEFAULT_SITE_NAME, bgUrl: '',
  bg: { global: 'none', pages: {}, mask: 55, blur: 0, card: 86, side: false, custom: [] },
  bgU: { global: null, pages: {}, mask: 55, blur: 0, card: 86, side: false }, tmetric: 'cost', recentKind: 'all', logModel: 'all', logCh: 'all', dr: { trend: '30d', logs: '7d', channels: '7d', keys: '7d' }, drCustom: {}, drOpen: null, smetric: 'cost', cfg: { ttfb: 15, total: 600, baseUrl: location.origin, openaiPath: '/v1' }, rankBy: 'cost', chSel: [], chCat: 'all', chProto: 'all', hideBanner: false,
  playMode:'text',playImageVariant:'0',playImageCount:'1',playImages:[],playImageOperation:'generate',playInputFiles:[],playMask:null,playUploading:false,playImageConversation:null,playContinue:false,playImageAPI:'images',playRequestMode:'form',playRequestJSON:'',
  playModel: '', playCh: 'auto', playUser: '', playSys: '', playPrompt: '用一句话解释什么是大模型中转站。', playOut: '', playMeta: null, playing: false, playTimer: null,
};
const PREF_KEY = 'relay-ui-prefs-v2';
const prefs = { theme: matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light', accent: 'indigo', shape: 'soft', density: 'cozy', lang: 'zh-CN' };
try { Object.assign(prefs, JSON.parse(localStorage.getItem(PREF_KEY) || '{}')); } catch (e) { /* 读不到就用默认值 */ }
function applyPrefs() {
  if (typeof I18N !== 'undefined') prefs.lang = I18N.setLang(prefs.lang);
  Object.assign(document.documentElement.dataset, prefs);
  try { localStorage.setItem(PREF_KEY, JSON.stringify(prefs)); } catch (e) { /* 存不了不影响使用 */ }
}
const me = () => USERS.find(u => u.id === API.user?.id) || {id: API.user?.id, name: API.user?.name || '', email: API.user?.email || '', balance: 0, reserved: 0, month: 0, budget: 0, notifyBelow: 0};
/* 实际价格 = 标价 × 模型分组倍率 */
const priceOf = (m, i) => m.p[i] * groupOf(m).rate;

/* ---------- 调度策略：换渠道会让缓存作废，这里估算损失 ---------- */
/* ---------- 对外错误信息 ---------- */
/* 历史错误使用服务端当时保存的文案；修改当前规则不重写历史。 */
S.errSample = 'Rate limit exceeded. Please retry later.';
const errRaw = l => l.raw?.metadata?.upstream_error || D.errorHistory.find(e=>e.request_id===l.id)?.original_redacted || '未保留上游报错';
function rewriteErr(code,raw,id,log){const item=D.errorHistory.find(e=>e.request_id===id),ruleName=log?.raw?.metadata?.error_rule_name||item?.rule_name;return {text:raw||item?.client_text||'',rule:ruleName?{name:ruleName}:null,hidden:0};}
const lastDays = (n, off = 0) => DAYS.slice(DAYS.length - off - n, DAYS.length - off);
const myDays = n => lastDays(n).map(d => ({ date: d.date, label: d.label, mine: d.total * MY_SHARE, req: Math.round(d.req * MY_SHARE) }));

let CHART = null;   // 当前页面的图表数据
let TABLE = null;   // 当前页面的表格渲染函数，搜索时只重绘表格

/* ---------- 框架 ---------- */
function syncNavDrawer() {
  const open = Boolean(S.navOpen);
  const sideEl = $('#main-side');
  const scrimEl = $('.side-scrim');
  if (sideEl) sideEl.classList.toggle('open', open);
  if (scrimEl) scrimEl.classList.toggle('open', open);
  const btn = $('[data-act="toggleNav"]');
  if (btn) btn.setAttribute('aria-expanded', String(open));
  if (document.body) document.body.style.overflow = (S.ov || open) ? 'hidden' : '';
}
function side() {
  const u = me(), open = Boolean(S.navOpen);
  return `<div class="side-scrim${open ? ' open' : ''}" data-act="closeNav" aria-hidden="true"></div><aside id="main-side" class="side${open ? ' open' : ''}">
    <div class="brand"><div class="brand-mark">${ic('relay', 17)}</div><div class="brand-t"><b>${h(S.siteName)}</b><span>${S.role === 'admin' ? '管理控制台' : '用户中心'}</span></div><button type="button" class="btn ghost icon side-close" data-act="closeNav" aria-label="关闭菜单">${ic('x', 16)}</button></div>
    <nav class="nav" aria-label="主导航">${NAV[S.role].map(([g, items]) => (g ? `<div class="nav-g">${g}</div>` : '') + items.map(([p, t, i]) =>
      `<a href="#/${S.role}/${p}" class="${p === S.page ? 'on' : ''}"${p === S.page ? ' aria-current="page"' : ''}>${ic(i)}<span>${t}</span></a>`).join('')).join('')}</nav>
    <div class="side-foot">${API.user?.role === 'admin' ? `<a class="btn ghost" href="#/${S.role === 'admin' ? 'user/usage' : 'admin/overview'}">${S.role === 'admin' ? '我的用户中心' : '管理后台'}</a>` : ''}<button class="btn ghost" data-act="logout">退出登录</button>
      <div class="me"><div class="avatar">${h(u.name[0])}</div><div><b>${h(u.name)}</b><small>${h(u.email)}</small></div></div></div>
  </aside>`;
}
function stylePop() {
  return `<div class="pop" role="dialog" aria-label="风格预览">
    <div><div class="flabel">语言</div>${seg('pref', 'lang', prefs.lang || 'zh-CN', [['zh-CN', '中文'], ['en', 'English']], 'block')}</div>
    <div><div class="flabel">主题</div>${seg('pref', 'theme', prefs.theme, [['light', '浅色'], ['dark', '深色']], 'block')}</div>
    <div><div class="flabel">强调色</div>${seg('pref', 'accent', prefs.accent, [['ink', '墨黑'], ['indigo', '靛蓝'], ['teal', '青绿']], 'block')}</div>
    <div><div class="flabel">形状</div>${seg('pref', 'shape', prefs.shape, [['crisp', '利落'], ['soft', '柔和']], 'block')}</div>
    <div><div class="flabel">密度</div>${seg('pref', 'density', prefs.density, [['cozy', '舒适'], ['compact', '紧凑']], 'block')}</div>
    <div class="mut small">外观偏好会保存在你的账户中。</div>
  </div>`;
}
function topBar(title) {
  const dark = prefs.theme === 'dark', isEn = prefs.lang === 'en';
  return `<header class="top"><button type="button" class="btn ghost icon nav-toggle" data-act="toggleNav" aria-label="打开菜单" aria-expanded="${Boolean(S.navOpen)}" aria-controls="main-side">${ic('menu', 18)}</button><div class="crumb"><span class="crumb-pre">${S.role === 'admin' ? '管理后台' : '用户中心'} / </span><b>${title}</b></div><span class="sp"></span>
    <button class="btn top-noti" data-act="notifications" aria-label="通知，${D.notifications.unread||0} 条未读">${ic('megaphone')}<span class="top-lbl">通知</span>${D.notifications.unread?`<span class="tag">${D.notifications.unread}</span>`:''}</button>
    <button class="btn ghost sm" data-act="toggleLang" data-no-i18n="1" aria-label="切换语言" title="切换语言">${isEn ? '中文' : 'EN'}</button>
    <button class="btn ghost icon" data-act="pref" data-k="theme" data-v="${dark ? 'light' : 'dark'}" aria-label="切换到${dark ? '浅色' : '深色'}" title="切换到${dark ? '浅色' : '深色'}">${ic(dark ? 'sun' : 'moon')}</button>
    <div style="position:relative"><button class="btn top-style" data-act="style" aria-expanded="${S.styleOpen}">${ic('drop')}<span class="top-lbl">风格</span></button>${S.styleOpen ? stylePop() : ''}</div></header>`;
}
/* 浮动的批量操作条放在 body 下面：卡片开了背景模糊时，里面的 fixed 元素会跟着卡片定位 */
function drawBatch() {
  let el = $('#batchbar');
  if (!el) { el = document.createElement('div'); el.id = 'batchbar'; document.body.appendChild(el); }
  if (S.role !== 'admin' || S.page !== 'channels' || API.user?.role !== 'admin') {
    S.chSel = [];
    el.innerHTML = '';
    return;
  }
  const all = chRows(), selected = selectedChannelIds(all);
  S.chSel = selected;
  const header = $('#tbl [data-act="chSelAll"]');
  if (header) {
    header.checked = all.length > 0 && selected.length === all.length;
    header.indeterminate = selected.length > 0 && selected.length < all.length;
  }
  const checked = new Set(selected);
  for (const box of document.querySelectorAll('#tbl [data-act="chSel"]')) box.checked = checked.has(box.dataset.id);
  el.innerHTML = selected.length ? `<div class="batch"><b>已选 ${selected.length} 个渠道</b><button class="btn sm" data-act="chBatch" data-v="on">启用</button><button class="btn sm" data-act="chBatch" data-v="off">停用</button><button class="btn sm" data-act="chBatch" data-v="test">测试</button><button class="btn sm danger" data-act="chBatch" data-v="del">删除</button><span class="sp"></span><button class="btn sm ghost" data-act="chBatch" data-v="none">取消选择</button></div>` : '';
  if (typeof I18N !== 'undefined') I18N.apply(el);
}
let pageHtml = p => side() + `<div class="main">${topBar(p.t)}<main class="page">${banner()}
    <div class="ph"><div><h1>${p.t}</h1><p>${p.sub}</p></div><span class="sp"></span><div class="ph-act">${p.act || ''}</div></div>${p.body}</main></div>`;
function render() {
  if (!API.user) return;
  spClose();
  CHART = null; TABLE = null;
  const p = PAGES[S.role + '/' + S.page]();
  const root = $('#app');
  root.innerHTML = pageHtml(p);
  if (typeof I18N !== 'undefined') I18N.apply(root);
  document.title = (typeof I18N !== 'undefined' ? I18N.text(p.t) : p.t) + ' · ' + S.siteName;
  drawCharts();
  applyBg();
  drawBatch();
  pinPagedCols();
}
/* 分页表格的列宽按「所有页的数据」来定：先在看不见的地方把整张表排一遍，量出每列宽度，
   再写到当前页的表头上。这样翻页、换每页条数时列宽不变，表格不会左右跳。 */
let PG_ALL = false;
const pgTable = pg => { const el = pg.previousElementSibling; return el ? (el.matches('table') ? el : el.querySelector('table')) : null; };
function pinPagedCols() {
  if (typeof innerWidth === 'number' && innerWidth <= 820) return;
  const vis = [...$('#app').querySelectorAll('.pager')].map(pgTable);
  if (!vis.some(Boolean)) return;
  const keep = [CHART, TABLE];
  let full;
  PG_ALL = true;
  try { full = PAGES[S.role + '/' + S.page](); } finally { PG_ALL = false; [CHART, TABLE] = keep; }
  const box = document.createElement('div');
  box.className = 'app';
  box.setAttribute('aria-hidden', 'true');
  box.style.cssText = 'position:absolute;left:0;top:0;right:0;height:0;min-height:0;overflow:hidden;visibility:hidden;pointer-events:none';
  box.innerHTML = pageHtml(full);
  document.body.appendChild(box);
  const hid = [...box.querySelectorAll('.pager')].map(pgTable);
  const widths = hid.map(t => t ? [...t.querySelectorAll('thead th')].map(th => th.getBoundingClientRect().width) : null);
  box.remove();
  vis.forEach((t, i) => {
    const ths = t && [...t.querySelectorAll('thead th')], ws = widths[i];
    if (!ths || !ws || ws.length !== ths.length) return;
    ths.forEach((th, j) => { th.style.width = ws[j] + 'px'; });
  });
}
function toast(text, kind = 'good') {
  const el = document.createElement('div');
  el.className = `toast ${kind}`;
  const msg = typeof I18N !== 'undefined' ? I18N.text(text) : text;
  el.innerHTML = `<span class="st st-${kind}">${ST_IC[kind]}</span>${h(msg)}`;
  $('#toasts').appendChild(el);
  setTimeout(() => el.remove(), 2800);
}

/* ---------- 日期区间：一套控件驱动所有面板 ---------- */
const DR_PRESETS = [['today', '今天'], ['yesterday', '昨天'], ['7d', '近 7 天'], ['30d', '近 30 天'], ['90d', '近 90 天'], ['month', '本月']];
const drMidnight = days => { const d = new Date(NOW); d.setHours(0, 0, 0, 0); d.setDate(d.getDate() + days); return d; };
function drRange(key) {
  const k = S.dr[key] || '30d', c = S.drCustom[key] || {};
  if (k === 'today') return { from: drMidnight(0), to: null, label: '今天' };
  if (k === 'yesterday') return { from: drMidnight(-1), to: drMidnight(0), label: '昨天' };
  if (k === '7d') return { from: drMidnight(-6), to: null, label: '近 7 天' };
  if (k === '30d') return { from: drMidnight(-29), to: null, label: '近 30 天' };
  if (k === '90d') return { from: drMidnight(-89), to: null, label: '近 90 天' };
  if (k === 'month') return { from: new Date(NOW.getFullYear(), NOW.getMonth(), 1), to: null, label: '本月' };
  const from = c.from ? new Date(c.from + 'T00:00:00') : drMidnight(-6);
  const to = c.to ? new Date(c.to + 'T00:00:00') : null;
  if (to) to.setDate(to.getDate() + 1);
  return { from, to, label: `${ymd(from)} ~ ${c.to || ymd(NOW)}` };
}
/* 这个区间里有哪些天（图表用） */
function drDays(key) {
  const { from, to } = drRange(key);
  const list = DAYS.filter(d => d.date >= from && (!to || d.date < to));
  return list.length ? list : [DAYS[DAYS.length - 1]];
}
/* 时间点是否在区间里（日志、渠道统计用） */
function drMatch(dt, key) {
  const { from, to } = drRange(key);
  return dt >= from && (!to || dt < to);
}
function dateRange(key, extra) {
  const cur = S.dr[key] || '30d', open = S.drOpen === key, c = S.drCustom[key] || {};
  return `<div class="dr"><button class="btn" data-act="drOpen" data-k="${key}" aria-expanded="${open}">${ic('calendar', 15)}${drRange(key).label}${extra ? `<span class="mut small">${extra}</span>` : ''}${ic('chev', 14)}</button>
    ${open ? `<div class="dr-pop" role="dialog" aria-label="选择时间范围">
      ${DR_PRESETS.map(([v, t]) => `<button class="dr-row ${cur === v ? 'on' : ''}" data-act="drPick" data-k="${key}" data-v="${v}"><span class="ck16">${cur === v ? ic('check', 16) : ''}</span>${t}</button>`).join('')}
      <div class="dr-cust"><div class="mut small" style="margin-bottom:6px">自定义</div>
        <div style="display:flex;gap:6px;align-items:center"><input class="inp" type="date" value="${h(c.from || ymd(DAYS[0].date))}" data-dr="from" data-k="${key}" aria-label="开始日期"><span class="mut">~</span><input class="inp" type="date" value="${h(c.to || ymd(NOW))}" data-dr="to" data-k="${key}" aria-label="结束日期"></div>
        <div style="display:flex;gap:6px;margin-top:8px"><button class="btn sm primary" data-act="drPick" data-k="${key}" data-v="custom">应用</button><button class="btn sm ghost" data-act="drPick" data-k="${key}" data-v="30d">恢复默认</button></div>
      </div>
    </div>` : ''}</div>`;
}

/* ---------- 图表 ---------- */
/* 折线图：2px 线、悬停十字线、端点直接标数值（成功率、延迟这类不该从 0 起） */
function svgLine(w, days, s, fmt, tipFmt) {
  const H = 250, pl = 56, pr = 58, pt = 24, pb = 26, pw = w - pl - pr, ph = H - pt - pb;
  const vals = days.map(d => d[s.k]);
  let lo = Math.min(...vals), hi = Math.max(...vals);
  const pad = (hi - lo) * 0.3 || Math.max(hi * 0.04, 1e-6);
  lo = Math.max(0, lo - pad); hi = hi + pad;
  const y = v => pt + ph - (v - lo) / (hi - lo) * ph;
  const X = i => pl + (days.length === 1 ? pw / 2 : i * pw / (days.length - 1));
  const step = (hi - lo) / 3;
  let g = '';
  for (let t = lo; t <= hi + 1e-9; t += step) {
    g += `<line class="grid-l" x1="${pl}" x2="${w - pr}" y1="${y(t)}" y2="${y(t)}"/><text class="axis" x="${pl - 8}" y="${y(t) + 4}" text-anchor="end">${fmt(t)}</text>`;
  }
  const path = days.map((d, i) => `${i ? 'L' : 'M'}${X(i).toFixed(1)},${y(d[s.k]).toFixed(1)}`).join('');
  const every = Math.max(1, Math.ceil(days.length / Math.max(1, Math.floor(pw / 56))));
  let crosses = '', dots = '', labels = '';
  const pk = vals.indexOf(Math.max(...vals));
  days.forEach((d, i) => {
    const bw = pw / days.length + 1;
    crosses += `<rect class="hit" x="${X(i) - bw / 2}" y="${pt}" width="${bw}" height="${ph}" data-tip="${h(`<b>${ymd(d.date)}</b><hr><div class="r"><span>${h(s.name)}</span><span>${tipFmt ? tipFmt(d[s.k]) : fmt(d[s.k])}</span></div><div class="r"><span>请求数</span><span>${d.req.toLocaleString('en-US')}</span></div>`)}"></rect><line class="cross" x1="${X(i)}" x2="${X(i)}" y1="${pt}" y2="${pt + ph}"/>`;
    if (days.length <= 32 || i === 0 || i === days.length - 1 || i === pk) dots += `<circle class="dot" cx="${X(i).toFixed(1)}" cy="${y(d[s.k]).toFixed(1)}" r="3" style="fill:${chartColor(s.c)}"/>`;
    if ((days.length - 1 - i) % every === 0) labels += `<text class="axis" x="${X(i)}" y="${H - 8}" text-anchor="middle">${d.label}</text>`;
  });
  const last = days[days.length - 1], e = y(last[s.k]);
  const label = `最近 ${days.length} 天${s.name}，最新 ${ymd(last.date)} 是 ${tipFmt ? tipFmt(last[s.k]) : fmt(last[s.k])}，最高是 ${days[pk].label} 的 ${tipFmt ? tipFmt(days[pk][s.k]) : fmt(days[pk][s.k])}。按左右方向键逐日查看。`;
  return `<svg height="${H}" viewBox="0 0 ${w} ${H}" role="img" tabindex="0" aria-label="${h(label)}">
    ${g}<line class="base" x1="${pl}" x2="${w - pr}" y1="${pt + ph}" y2="${pt + ph}"/>
    <path class="ln" d="${path}" style="stroke:${chartColor(s.c)}"/>
    <line class="cross" x1="${X(days.length - 1)}" x2="${X(days.length - 1)}" y1="${pt}" y2="${pt + ph}" style="stroke:${chartColor(s.c)};opacity:.5"/>
    ${dots}<text class="dl" x="${Math.min(w - 6, X(days.length - 1) + 8)}" y="${Math.max(14, e - 8)}" text-anchor="${X(days.length - 1) + 60 > w ? 'end' : 'start'}">${tipFmt ? tipFmt(last[s.k]) : fmt(last[s.k])}</text>
    <text class="axis" x="${pl}" y="14" text-anchor="start">纵轴不从 0 开始：${fmt(lo)} ~ ${fmt(hi)}</text>${crosses}${labels}</svg>`;
}
/* 一整块占比条：一个整体切成几段，段内标占比，图例只列名字 */
const SEGBAR_INK = { '--s4': 'var(--ink)' };
function segBar(items, unitFmt) {
  const total = sum(items, x => x.v) || 1;
  return `<div class="segbar" role="group" aria-label="占比：${items.map(x => x.name + ' ' + (x.v / total * 100).toFixed(0) + '%').join('，')}">${items.map(x => {
    const pc = x.v / total * 100;
    const tip = `<b>${h(x.name)}</b><hr><div class="r"><span>金额</span><span>${unitFmt(x.v)}</span></div><div class="r"><span>占比</span><span>${pc.toFixed(1)}%</span></div>`;
    return `<div class="sgb" style="flex:${Math.max(pc, 0.5)};background:${chartColor(x.c)}"${x.q ? ` tabindex="0" data-act="drill" data-q="${h(x.q)}"` : ''} data-tip="${h(tip)}">${pc >= 11 ? `<span style="color:${SEGBAR_INK[x.c] || '#fff'}">${pc.toFixed(0)}%</span>` : ''}</div>`;
  }).join('')}</div>
  <div class="legend">${items.map(x => `<span><i style="background:${chartColor(x.c)}"></i>${h(x.name)}</span>`).join('')}</div>`;
}
const chName = id => chan(id)?.name || D.periods.all?.channels?.find(row=>row.channel_id===id)?.name || '已删除的渠道';
function niceStep(x) {
  const p = Math.pow(10, Math.floor(Math.log10(x))), f = x / p;
  return (f <= 1 ? 1 : f <= 2 ? 2 : f <= 2.5 ? 2.5 : f <= 5 ? 5 : 10) * p;
}
function spark(vals) {
  if (vals.length < 2) return '';
  const w = 84, hh = 28, p = 5, mn = Math.min(...vals), mx = Math.max(...vals);
  const pts = vals.map((v, i) => [p + i * (w - 2 * p) / (vals.length - 1), hh - p - (mx === mn ? 0.5 : (v - mn) / (mx - mn)) * (hh - 2 * p)]);
  const e = pts[pts.length - 1];
  return `<svg class="spark" width="${w}" height="${hh}" aria-hidden="true"><polyline class="ln" points="${pts.map(q => q[0].toFixed(1) + ',' + q[1].toFixed(1)).join(' ')}"/><circle class="pt" cx="${e[0].toFixed(1)}" cy="${e[1].toFixed(1)}" r="3.5"/></svg>`;
}
function svgDaily(w, days, series, fmt0, axis0) {
  const fmt = fmt0 || money, axisFmt = axis0 || (t => '$' + +t.toFixed(2));
  const H = 250, pl = 44, pr = 12, pt = 20, pb = 26, pw = w - pl - pr, ph = H - pt - pb;
  const tot = d => sum(series, s => d[s.k]);
  const max = Math.max(...days.map(tot));
  const step = niceStep(max / 4), topV = Math.ceil(max / step) * step;
  const y = v => pt + ph - v / topV * ph;
  const band = pw / days.length, bw = Math.min(24, Math.max(3, band * 0.6));
  const roundTop = (x, yy, ww, hh, r) => `M${x},${yy + hh}V${yy + r}Q${x},${yy} ${x + r},${yy}H${x + ww - r}Q${x + ww},${yy} ${x + ww},${yy + r}V${yy + hh}Z`;
  let g = '';
  for (let t = 0; t <= topV + 1e-9; t += step) {
    if (t) g += `<line class="grid-l" x1="${pl}" x2="${w - pr}" y1="${y(t)}" y2="${y(t)}"/>`;
    g += `<text class="axis" x="${pl - 8}" y="${y(t) + 4}" text-anchor="end">${axisFmt(t)}</text>`;
  }
  const every = Math.max(1, Math.ceil(days.length / Math.max(1, Math.floor(pw / 56))));
  const pk = days.reduce((b, d, i) => tot(d) > tot(days[b]) ? i : b, 0);
  let hits = '';
  days.forEach((d, i) => {
    const x = pl + band * i + (band - bw) / 2, cx = pl + band * (i + 0.5);
    let cum = 0;
    series.forEach((s, si) => {
      const v = d[s.k]; let y0 = y(cum + v), y1 = y(cum); cum += v;
      const last = si === series.length - 1;
      if (si > 0) y1 -= 1;          // 相邻色块之间留 2px 底色间隙
      if (!last) y0 += 1;
      const hh = y1 - y0;
      if (hh < 0.5) return;
      g += last ? `<path d="${roundTop(x, y0, bw, hh, Math.min(4, bw / 2, hh))}" style="fill:${chartColor(s.c)}"/>`
        : `<rect x="${x}" y="${y0}" width="${bw}" height="${hh}" style="fill:${chartColor(s.c)}"/>`;
    });
    if ((days.length - 1 - i) % every === 0) g += `<text class="axis" x="${cx}" y="${H - 8}" text-anchor="middle">${d.label}</text>`;
    // 只标最高的一天和今天，其余靠坐标轴和悬停
    if (i === pk || (i === days.length - 1 && Math.abs(i - pk) * band > 48)) g += `<text class="dl" x="${cx}" y="${y(tot(d)) - 6}" text-anchor="middle">${fmt(tot(d))}</text>`;
    const tip = `<b>${ymd(d.date)}</b><hr>` + series.map(s => `<div class="r"><span><i style="background:${chartColor(s.c)}"></i>${h(s.name)}</span><span>${fmt(d[s.k])}</span></div>`).join('')
      + (series.length > 1 ? `<hr><div class="r"><span>合计</span><span>${fmt(tot(d))}</span></div>` : '')
      + (series[0].k === 'req' ? '' : `<div class="r"><span>请求数</span><span>${d.req.toLocaleString('en-US')}</span></div>`);
    hits += `<rect class="hit" x="${pl + band * i}" y="${pt}" width="${band}" height="${ph}" data-tip="${h(tip)}"/>`;
  });
  const label = `最近 ${days.length} 天每日${series.length === 1 ? series[0].name : '花费'}，合计 ${fmt(sum(days, tot))}，最高是 ${days[pk].label} 的 ${fmt(tot(days[pk]))}。按左右方向键逐日查看。`;
  return `<svg height="${H}" viewBox="0 0 ${w} ${H}" role="img" tabindex="0" aria-label="${h(label)}">${g}<line class="base" x1="${pl}" x2="${w - pr}" y1="${y(0)}" y2="${y(0)}"/>${hits}</svg>`;
}
function modelHealthBuckets(name) {
  if (Array.isArray(MODEL_HEALTH[name]) && MODEL_HEALTH[name].length === 24) return MODEL_HEALTH[name];
  const hourNow = Math.floor(Date.now() / 3600000) * 3600000;
  return Array.from({ length: 24 }, (_, i) => ({
    from: hourNow - (23 - i) * 3600000,
    req: 0, ok: 0, fail: 0, rate: null, ttfb: null,
  }));
}
function svgModelHealth(w, buckets, modelName) {
  const H = 196, pl = 38, pr = 12, pt = 18, pb = 24, pw = Math.max(120, w - pl - pr), ph = H - pt - pb;
  const max = Math.max(...buckets.map(b => b.req), 0);
  const step = max === 0 ? 1 : Math.max(1, Math.ceil(niceStep(max / 4)));
  const topV = max === 0 ? 4 : Math.ceil(max / step) * step;
  const y = v => pt + ph - v / topV * ph;
  const band = pw / buckets.length, bw = Math.min(20, Math.max(4, band * 0.62));
  const roundTop = (x, yy, ww, hh, r) => `M${x},${yy + hh}V${yy + r}Q${x},${yy} ${x + r},${yy}H${x + ww - r}Q${x + ww},${yy} ${x + ww},${yy + r}V${yy + hh}Z`;
  const tickFmt = t => t >= 10000 ? compactNum(t) : t.toLocaleString('en-US');
  let g = '';
  for (let t = 0; t <= topV; t += step) {
    if (t) g += `<line class="grid-l solid" x1="${pl}" x2="${w - pr}" y1="${y(t)}" y2="${y(t)}"/>`;
    g += `<text class="axis" x="${pl - 8}" y="${y(t) + 4}" text-anchor="end">${tickFmt(t)}</text>`;
  }
  const every = pw < 360 ? 6 : pw < 540 ? 4 : 3;
  const pk = max > 0 ? buckets.reduce((best, b, i) => b.req > buckets[best].req ? i : best, 0) : -1;
  let hits = '';
  buckets.forEach((b, i) => {
    const x = pl + band * i + (band - bw) / 2, cx = pl + band * (i + 0.5);
    const dt = D.date(new Date(b.from).toISOString()) || new Date(b.from);
    const hr = pad(dt.getHours());
    if (b.req === 0) {
      g += `<rect x="${x.toFixed(1)}" y="${(pt + ph - 2).toFixed(1)}" width="${bw.toFixed(1)}" height="2" rx="1" style="fill:var(--wash-2)"/>`;
    } else {
      const okVal = b.ok, failVal = b.fail;
      const both = okVal > 0 && failVal > 0;
      if (okVal > 0) {
        let y0 = y(okVal), y1 = y(0);
        if (both) y0 = Math.min(y1 - 2, y0 + 1);
        const hh = Math.max(2, y1 - y0);
        y0 = y1 - hh;
        g += failVal === 0
          ? `<path d="${roundTop(x, y0, bw, hh, Math.min(4, bw / 2, hh))}" style="fill:var(--good)"/>`
          : `<rect x="${x.toFixed(1)}" y="${y0.toFixed(1)}" width="${bw.toFixed(1)}" height="${hh.toFixed(1)}" style="fill:var(--good)"/>`;
      }
      if (failVal > 0) {
        let y0 = y(okVal + failVal), y1 = y(okVal);
        if (both) y1 = Math.max(y0 + 2, y1 - 1);
        const hh = Math.max(2, y1 - y0);
        y0 = y1 - hh;
        g += `<path d="${roundTop(x, y0, bw, hh, Math.min(4, bw / 2, hh))}" style="fill:var(--critical)"/>`;
      }
      if (i === pk) {
        g += `<text class="dl" x="${cx.toFixed(1)}" y="${Math.max(pt - 3, y(b.req) - 5).toFixed(1)}" text-anchor="middle">${tickFmt(b.req)}</text>`;
      }
    }
    if ((buckets.length - 1 - i) % every === 0) {
      g += `<text class="axis" x="${cx.toFixed(1)}" y="${H - 6}" text-anchor="middle">${hr}:00</text>`;
    }
    const tip = `<b>${h(mmdd(dt))} ${hr}:00 – ${hr}:59</b><hr>` + (b.req
      ? `<div class="r"><span><i class="lk-sm" style="background:var(--good)"></i>成功</span><span><b>${b.ok.toLocaleString('en-US')}</b> 次</span></div>`
        + `<div class="r"><span><i class="lk-sm" style="background:var(--critical)"></i>失败</span><span><b>${b.fail.toLocaleString('en-US')}</b> 次</span></div><hr>`
        + `<div class="r"><span>合计 / 成功率</span><span>${b.req.toLocaleString('en-US')} 次 · ${b.rate.toFixed(1)}%</span></div>`
        + (b.ttfb != null ? `<div class="r"><span>平均首字延迟</span><span>${dur(b.ttfb)}</span></div>` : '')
      : '<div class="r"><span>本小时暂无实际请求</span><span>0 次</span></div>');
    hits += `<rect class="hit" x="${(pl + band * i).toFixed(1)}" y="${pt}" width="${band.toFixed(1)}" height="${ph}" data-tip="${h(tip)}"/>`;
  });
  const totalReq = sum(buckets, b => b.req), totalOk = sum(buckets, b => b.ok), totalFail = sum(buckets, b => b.fail);
  const label = `${modelName} 近 24 小时实际请求健康状态，共 ${totalReq} 次请求，成功 ${totalOk} 次，失败 ${totalFail} 次。按左右方向键逐小时查看。`;
  return `<svg height="${H}" viewBox="0 0 ${w} ${H}" role="img" tabindex="0" aria-label="${h(label)}">${g}<line class="base" x1="${pl}" x2="${w - pr}" y1="${y(0)}" y2="${y(0)}"/>${hits}</svg>`;
}
function modelHealthSection(modelName) {
  const buckets = modelHealthBuckets(modelName);
  const totalReq = sum(buckets, b => b.req), totalOk = sum(buckets, b => b.ok), totalFail = sum(buckets, b => b.fail);
  const rate = totalReq ? totalOk / totalReq * 100 : null;
  const lv = hLevel(rate);
  const view = S.mhView === 'table' ? 'table' : 'chart';
  CHART = { modelHealth: { buckets, model: modelName } };
  const tableHtml = () => `<div class="chart-table"><table class="tbl"><thead><tr><th>时段（${h(D.settings.site?.timezone || 'Asia/Shanghai')}）</th><th class="num">成功</th><th class="num">失败</th><th class="num">合计</th><th class="num">成功率</th></tr></thead><tbody>${[...buckets].reverse().map(b => {
    const dt = D.date(new Date(b.from).toISOString()) || new Date(b.from);
    const hr = pad(dt.getHours());
    return `<tr><td class="mono">${h(mmdd(dt))} ${hr}:00–${hr}:59</td><td class="num">${b.ok.toLocaleString('en-US')}</td><td class="num">${b.fail.toLocaleString('en-US')}</td><td class="num">${b.req.toLocaleString('en-US')}</td><td class="num">${b.rate == null ? '—' : b.rate.toFixed(1) + '%'}</td></tr>`;
  }).join('')}</tbody></table></div>`;
  return `<div class="sec" data-model-health="${h(modelName)}">
    <div class="mh-head">
      <div class="sec-t">近 24 小时请求健康状态</div>
      ${totalReq ? st(...H_LABEL[lv]) : st('off', '近 24 小时暂无请求')}
      <span class="sp"></span>
      ${seg('set', 'mhView', view, [['chart', '图表'], ['table', '表格']])}
    </div>
    <div class="mh-summary">
      <div><span class="sub small">24 小时成功率</span><b>${rate == null ? '—' : rate.toFixed(1) + '%'}</b></div>
      <div><span class="sub small">实际请求总数</span><b>${totalReq.toLocaleString('en-US')}</b></div>
      <div><span class="sub small">成功</span><b>${totalOk.toLocaleString('en-US')}</b></div>
      <div><span class="sub small">失败</span><b>${totalFail.toLocaleString('en-US')}</b></div>
    </div>
    ${view === 'table'
      ? tableHtml()
      : `<div class="chart mh-chart" data-chart></div><div class="mh-legend"><span><i style="background:var(--good)"></i>成功</span><span><i style="background:var(--critical)"></i>失败</span><span class="mh-note">按 1 小时间隔统计实际请求（不含探测），悬停查看各小时成功/失败数</span></div>`}
  </div>`;
}
function drawCharts() {
  const el = $('[data-chart]');
  if (!el || !CHART || !el.clientWidth) return;
  el.innerHTML = CHART.modelHealth
    ? svgModelHealth(el.clientWidth, CHART.modelHealth.buckets, CHART.modelHealth.model)
    : CHART.trend
      ? svgTrend(el.clientWidth, CHART.trend.cur, CHART.trend.prev, CHART.trend.k, CHART.trend.name, CHART.trend.fmt, CHART.trend.axisFmt)
      : CHART.line
        ? svgLine(el.clientWidth, CHART.days, CHART.line, CHART.fmt, CHART.tip)
        : svgDaily(el.clientWidth, CHART.days, CHART.series, CHART.fmt, CHART.axis);
}
function chartCard(title, note) {
  const { days, series } = CHART, multi = series.length > 1;
  const table = () => `<div class="chart-table"><table class="tbl"><thead><tr><th>日期</th>${series.map(s => `<th class="num">${h(s.name)}</th>`).join('')}${multi ? '<th class="num">合计</th>' : ''}<th class="num">请求数</th></tr></thead><tbody>${
    [...days].reverse().map(d => `<tr><td class="mono">${ymd(d.date)}</td>${series.map(s => `<td class="num">${money(d[s.k])}</td>`).join('')}${multi ? `<td class="num">${money(sum(series, s => d[s.k]))}</td>` : ''}<td class="num">${d.req.toLocaleString('en-US')}</td></tr>`).join('')}</tbody></table></div>`;
  return `<div class="card"><div class="card-h"><h3>${title}</h3><span class="mut small">${note}</span><span class="sp"></span>${seg('set', 'view', S.view, [['chart', '图表'], ['table', '表格']])}</div>
    ${S.view === 'table' ? table() : (multi ? `<div class="legend">${series.map(s => `<span><i style="background:${chartColor(s.c)}"></i>${h(s.name)}</span>`).join('')}</div>` : '') + '<div class="chart" data-chart></div>'}</div>`;
}
function tile(label, value, delta, tone, vals, tail) {
  return `<div class="card tile"><div class="l">${label}</div><div class="row"><div class="v">${value}</div>${vals ? spark(vals) : ''}</div><div class="d">${delta ? `<b class="${tone}">${delta}</b> ` : ''}${tail}</div></div>`;
}
function rank(items, fmt) {
  const max = Math.max(...items.map(x => x.v)) || 1;
  return `<div class="rank">${items.map(x => `<div class="rank-row" tabindex="0"${x.q ? ` data-act="drill" data-q="${h(x.q)}"` : ''} data-tip="${h(x.tip)}"><span class="n mono">${h(x.name)}</span><span class="b"><i style="width:${x.v / max * 100}%"></i></span><span class="v">${fmt(x.v)}</span></div>`).join('')}</div>`;
}
const rangeSeg = () => seg('set', 'range', S.range, [[7, '近 7 天'], [30, '近 30 天']]);

/* ---------- 统计辅助：都从调用日志和汇总里现算，保证各处数字对得上 ---------- */
/* 一个模型分组近 30 天的花费 */
function groupSpend(name) { return GROUPS.find(g => g.name === name)?.spent || 0; }
/* ---------- 统计口径：token、速度、缓存、分位数 ---------- */
const pct = (vals, p) => {
  if (!vals.length) return 0;
  const a = [...vals].sort((x, y) => x - y);
  return a[Math.min(a.length - 1, Math.floor(p * (a.length - 1)))];
};
const fmtTps = v => v ? v.toFixed(1) + ' tok/s' : '—';
/* 一次请求或一个范围的 token 组成 */
const tokOf = list => ({ tin: sum(list, x => x.tin), tout: sum(list, x => x.tout), tcache: sum(list, x => x.tcache), tcw: sum(list, x => x.tcw || 0), treason: sum(list, x => x.treason || 0) });
const tokAll = t => t.tin + t.tout + t.tcache + (t.tcw || 0);
const cacheRate = t => t.tcache ? t.tcache / (t.tin + t.tcache + (t.tcw || 0)) * 100 : 0;
const tpsOf = list => {
  const ok = list.filter(x => x.tps > 0);
  return ok.length ? avg(ok, x => x.tps) : 0;
};
function userStats(name, key) {
  const mine = LOGS.filter(l => l.userId === name && (!key || drMatch(l.t, key))), okN = mine.filter(l => l.kind !== 'fail').length;
  const tok = tokOf(mine);
  return { n: mine.length, ok: okN, cost: sum(mine, l => l.cost), up: sum(mine, l => l.up), month: (USERS.find(u => u.id === name)?.month || 0), conc: Math.max(...mine.map(l => l.conc), 0), tok, tps: tpsOf(mine), cacheRate: cacheRate(tok) };
}
function keyStats(name, key) {
  const mine = LOGS.filter(l => l.keyId === name && (!key || drMatch(l.t, key))), okN = mine.filter(l => l.kind !== 'fail').length;
  const tok = tokOf(mine);
  return { n: mine.length, ok: okN, cost: sum(mine, l => l.cost), tok, tps: tpsOf(mine), cacheRate: cacheRate(tok), ips: [...new Set(mine.map(l => l.ip).filter(Boolean))] };
}
function chStats(id, key) {
  const at = LOGS.filter(l => !key || drMatch(l.t, key)).flatMap(l => l.attempts.filter(a => a.ch === id).map(a => ({ ...a, L: l })));
  if (!at.length) return { n: 0, ok: 0, err: 0, succ: null, ttfb: null, p95: null, tps: 0, cacheRate: 0, cost: 0, tok: { tin: 0, tout: 0, tcache: 0 }, conc: 0, byCode: [] };
  const okAt = at.filter(a => a.code === 200);
  const byCode = {};
  at.filter(a => a.code !== 200).forEach(a => {
    byCode[a.code] = byCode[a.code] || { code: a.code, reason: a.reason, n: 0 };
    byCode[a.code].n++;
  });
  const tok = tokOf(okAt.map(a => a.L));
  return {
    n: at.length, ok: okAt.length, err: at.length - okAt.length, succ: okAt.length / at.length * 100,
    ttfb: okAt.length ? avg(okAt, a => a.L.ttfb) : null,
    p95: okAt.length ? pct(okAt.map(a => a.L.ttfb), 0.95) : null,
    tps: okAt.length ? avg(okAt.filter(a => a.L.tps > 0), a => a.L.tps) || 0 : 0,
    cacheRate: cacheRate(tok),
    cost: sum(at, a => a.cost || 0),
    tok,
    conc: Math.max(...at.map(a => a.L.conc)),
    byCode: Object.values(byCode).sort((a, b) => b.n - a.n),
  };
}
/* 延迟分位：首字和总耗时 */
function latencyCard(logs) {
  const ok = logs.filter(l => l.kind !== 'fail' && l.total > 0);
  const rows = [
    { label: '首字延迟', vals: ok.map(l => l.ttfb * 1000), unit: 'ms', fmt: v => Math.round(v) + ' ms' },
    { label: '总耗时', vals: ok.map(l => l.total * 1000), unit: 'ms', fmt: v => (v / 1000).toFixed(1) + ' s' },
  ];
  const max = Math.max(...rows.flatMap(r => [pct(r.vals, 0.99), 1]));
  return `<div class="lat">
    <div class="lat-h"><span>指标</span><span>P50</span><span>P95</span><span>P99</span><span>最长</span></div>
    ${rows.map(r => `<div class="lat-row">
      <span class="sub">${r.label}</span>
      ${[0.5, 0.95, 0.99].map(p => { const v = pct(r.vals, p); return `<span class="lat-v"><b>${r.fmt(v)}</b><i class="meter"><i style="width:${Math.min(100, v / max * 100)}%;background:${p >= 0.95 ? 'var(--warning)' : 'var(--s1)'}"></i></i></span>`; }).join('')}
      <span class="lat-v mono">${r.fmt(Math.max(...r.vals, 0))}</span></div>`).join('')}
    <div class="mut small" style="margin-top:8px">基于 ${ok.length} 次成功的请求；P95 指 95% 的请求快于这个值。</div>
  </div>`;
}

/* ---------- 两个首页共用：健康条、周期对比趋势、最近调用、指标卡 ---------- */
const hLevel = r => r == null ? 'none' : r >= 99 ? 'good' : r >= 90 ? 'warn' : 'crit';
const H_LABEL = { good: ['good', '正常'], warn: ['warning', '波动'], crit: ['critical', '故障'], none: ['off', '无数据'] };
/* 把若干渠道的 24 个小时格合并（看一个模型的健康时，要合并它路由里的所有渠道） */
function healthOf(ids) {
  return Array.from({ length: 24 }, (_, i) => {
    const bs = ids.map(id => HEALTH[id] && HEALTH[id][i]).filter(Boolean);
    const req = sum(bs, b => b.req), ok = sum(bs, b => b.ok), probes = sum(bs, b => b.probes), probeOk = sum(bs, b => b.probeOk);
    const n = req + probes, tt = bs.filter(b => b.ttfb != null);
    return { req, ok, probes, probeOk, n, rate: n ? (ok + probeOk) / n * 100 : null, ttfb: tt.length ? avg(tt, b => b.ttfb) : null };
  });
}
const health24 = bs => { const n = sum(bs, b => b.n); return n ? sum(bs, b => b.ok + b.probeOk) / n * 100 : null; };
/* 当前状态看最近一个有数据的小时 */
const healthNow = bs => { const last = bs.slice(-3).filter(b => b.rate != null); return hLevel(last.length ? health24(last) : null); };
function healthStrip(bs, showProbe) {
  const rate = health24(bs);
  return `<div class="hstrip" role="img" aria-label="最近 24 小时可用率 ${rate == null ? '无数据' : rate.toFixed(2) + '%'}，每格 1 小时">${bs.map((b, i) => {
    const hr = pad(new Date(NOW.getTime() - (23 - i) * 3600e3).getHours());
    const tip = `<b>${hr}:00 – ${hr}:59</b><hr>` + (b.rate == null ? '<div class="r"><span>这个小时没有请求' + (showProbe ? '，也没有探活' : '') + '</span><span></span></div>'
      : `<div class="r"><span>可用率</span><span>${b.rate.toFixed(1)}%</span></div><div class="r"><span>真实请求</span><span>${b.req ? b.ok + ' / ' + b.req : '无'}</span></div>${showProbe ? `<div class="r"><span>探活</span><span>${b.probeOk} / ${b.probes}</span></div>` : ''}<div class="r"><span>首字延迟</span><span>${b.ttfb ? dur(b.ttfb) : '—'}</span></div>`);
    return `<i class="ht ht-${hLevel(b.rate)}" data-tip="${h(tip)}"></i>`;
  }).join('')}</div>`;
}
function healthRow(name, sub, bs, showProbe, attrs, status) {
  const rate = health24(bs), lv = healthNow(bs), tt = bs.filter(b => b.ttfb != null);
  const inner = `<span class="hname"><b>${h(name)}</b><small>${sub}</small></span>${healthStrip(bs, showProbe)}
    <span class="hpct"><b class="mono">${rate == null ? '—' : rate.toFixed(2) + '%'}</b><small>${tt.length ? '首字 ' + dur(avg(tt, b => b.ttfb)) : '没有探活'}</small></span>${status || st(...H_LABEL[lv])}`;
  return attrs ? `<button class="hrow" ${attrs}>${inner}</button>` : `<div class="hrow">${inner}</div>`;
}
const healthLegend = showProbe => `<div class="hlegend"><span><i class="ht ht-good"></i>≥ 99%</span><span><i class="ht ht-warn"></i>90% – 99%</span><span><i class="ht ht-crit"></i>&lt; 90%</span><span><i class="ht ht-none"></i>无数据</span><span class="sp"></span><span>每格 1 小时，越靠右越新${showProbe ? '；没流量的时段用探活结果补' : ''}</span></div>`;

/* 把每日汇总换算成某个视角（全站或单个用户）的口径 */
const scopeDays = (list, share) => list.map(d => ({ ...d, date: d.date, label: d.label, cost: d.total * share, req: Math.round(d.req * share), tok: Math.round(d.tok * share), tin: Math.round(d.tin * share), tout: Math.round(d.tout * share), tcache: Math.round(d.tcache * share), tcw: Math.round(d.tcw * share), treason: Math.round(d.treason * share), succ: d.succ, ttfb: d.ttfb, tps: d.tps }));
function periodKpi(cur, prev) {
  const has = prev.length > 0;
  const pctD = (v, v0, upGood) => { if (!has || !v0) return ['', '']; const p = (v - v0) / v0 * 100; return [signed(p, 1, '%'), upGood == null || Math.abs(p) < 0.05 ? '' : (upGood ? p > 0 : p < 0) ? 'good' : 'bad']; };
  const absD = (v, v0, digits, unit, upGood) => { if (!has) return ['', '']; const d = v - v0; return [signed(d, digits, unit), Math.abs(d) < Math.pow(10, -digits) / 2 ? '' : (upGood ? d > 0 : d < 0) ? 'good' : 'bad']; };
  const totals = rows => {const req=sum(rows,d=>d.req),ttfbN=sum(rows,d=>d.ttfbN||0),tpsN=sum(rows,d=>d.tpsN||0);return {cost:sum(rows,d=>d.cost),req,tok:sum(rows,d=>d.tok),succ:req?sum(rows,d=>d.ok||0)/req*100:0,ttfb:ttfbN?sum(rows,d=>d.ttfbSum||0)/ttfbN*1000:0,tps:tpsN?sum(rows,d=>d.tpsSum||0)/tpsN:0,ttfbN,tpsN};};
  const c=totals(cur),p=has?totals(prev):{};
  const vs = has ? '较上一周期' : '没有更早的数据可比';
  return {
    c, vs,
    tiles: [
      tile('花费', money(c.cost), ...pctD(c.cost, p.cost), cur.map(d => d.cost), vs),
      tile('请求数', c.req.toLocaleString('en-US'), ...pctD(c.req, p.req), cur.map(d => d.req), vs),
      tile('token', tok(c.tok), ...pctD(c.tok, p.tok), cur.map(d => d.tok), vs),
      tile('请求成功率', c.req ? c.succ.toFixed(2) + '%' : '—', ...absD(c.succ, p.succ, 2, ' 个百分点', true), cur.map(d => d.succ), vs),
      tile('平均首字延迟', c.ttfbN ? Math.round(c.ttfb) + ' ms' : '—', ...absD(Math.round(c.ttfb), Math.round(p.ttfb), 0, ' ms', false), cur.map(d => d.ttfb), vs),
      tile('平均输出速度', fmtTps(c.tps), ...absD(c.tps, p.tps, 1, ' tok/s', true), cur.map(d => d.tps), vs),
    ].join(''),
  };
}

/* 趋势图：当前周期实线 + 上一周期虚线，从 0 起 */
const TMETRIC = { cost: ['花费', money, t => '$' + compactNum(+t.toFixed(2))], req: ['请求数', v => Math.round(v).toLocaleString('en-US'), t => compactNum(t)], tok: ['token', tok, t => compactNum(t)] };
function svgTrend(w, cur, prev, k, name, fmt, axisFmt) {
  const H = 264, pl = 52, pr = 18, pt = 14, pb = 26, pw = w - pl - pr, ph = H - pt - pb;
  const pv = prev.slice(-cur.length);
  const max = Math.max(...cur.map(d => d[k]), ...pv.map(d => d[k]), 1e-9);
  const step = niceStep(max / 4), top = Math.ceil(max / step) * step;
  const y = v => pt + ph - v / top * ph;
  const X = i => pl + (cur.length === 1 ? pw / 2 : i * pw / (cur.length - 1));
  let g = '';
  for (let t = 0; t <= top + 1e-9; t += step) {
    if (t) g += `<line class="grid-l" x1="${pl}" x2="${w - pr}" y1="${y(t)}" y2="${y(t)}"/>`;
    g += `<text class="axis" x="${pl - 8}" y="${y(t) + 4}" text-anchor="end">${axisFmt(t)}</text>`;
  }
  const path = arr => arr.map((d, i) => `${i ? 'L' : 'M'}${X(i).toFixed(1)},${y(d[k]).toFixed(1)}`).join('');
  const every = Math.max(1, Math.ceil(cur.length / Math.max(1, Math.floor(pw / 60))));
  let hits = '', labels = '';
  cur.forEach((d, i) => {
    const bw = pw / cur.length + 1, p0 = pv[i];
    const tip = `<b>${ymd(d.date)}</b><hr><div class="r"><span><i style="background:var(--s1)"></i>当前周期</span><span>${fmt(d[k])}</span></div>` + (p0 ? `<div class="r"><span><i style="background:var(--ink-3)"></i>上一周期（${p0.label}）</span><span>${fmt(p0[k])}</span></div>` : '');
    hits += `<rect class="hit" x="${X(i) - bw / 2}" y="${pt}" width="${bw}" height="${ph}" data-tip="${h(tip)}"></rect><line class="cross" x1="${X(i)}" x2="${X(i)}" y1="${pt}" y2="${pt + ph}"/>`;
    if ((cur.length - 1 - i) % every === 0) labels += `<text class="axis" x="${X(i)}" y="${H - 8}" text-anchor="middle">${d.label}</text>`;
  });
  const last = cur[cur.length - 1], ex = X(cur.length - 1), ey = y(last[k]);
  const area = cur.length > 1 ? `<path class="area" d="${path(cur)}L${ex.toFixed(1)},${y(0)}L${X(0).toFixed(1)},${y(0)}Z" style="fill:var(--s1)"/>` : '';
  const label = `${name}趋势，共 ${cur.length} 天，合计 ${fmt(sum(cur, d => d[k]))}，最新一天 ${fmt(last[k])}。按左右方向键逐日查看。`;
  return `<svg height="${H}" viewBox="0 0 ${w} ${H}" role="img" tabindex="0" aria-label="${h(label)}">${g}<line class="base" x1="${pl}" x2="${w - pr}" y1="${y(0)}" y2="${y(0)}"/>
    ${area}${pv.length > 1 ? `<path class="ln prev" d="${path(pv)}"/>` : ''}${cur.length > 1 ? `<path class="ln" d="${path(cur)}" style="stroke:var(--s1)"/>` : ''}
    <circle class="dot" cx="${ex.toFixed(1)}" cy="${ey.toFixed(1)}" r="5" style="fill:var(--s1)"/>${hits}${labels}</svg>`;
}
function trendCard(cur, prev, note) {
  const k = TMETRIC[S.tmetric] ? S.tmetric : 'cost', [name, fmt, axisFmt] = TMETRIC[k];
  const total = sum(cur, d => d[k]), total0 = sum(prev, d => d[k]);
  CHART = { trend: { cur, prev, k, name, fmt, axisFmt } };
  const pv = prev.slice(-cur.length);
  const table = () => `<div class="chart-table"><table class="tbl"><thead><tr><th>日期</th><th class="num">当前周期</th><th class="num">上一周期</th><th class="num">变化</th></tr></thead><tbody>${[...cur].map((d, i) => ({ d, p: pv[i] })).reverse().map(x => `<tr><td class="mono">${ymd(x.d.date)}</td><td class="num">${fmt(x.d[k])}</td><td class="num">${x.p ? fmt(x.p[k]) : '—'}</td><td class="num">${x.p && x.p[k] ? signed((x.d[k] - x.p[k]) / x.p[k] * 100, 1, '%') : '—'}</td></tr>`).join('')}</tbody></table></div>`;
  return `<div class="card"><div class="card-h"><h3>用量趋势</h3><span class="mut small">${note}</span><span class="sp"></span>${seg('set', 'tmetric', k, Object.entries(TMETRIC).map(([key, v]) => [key, v[0]]))}${seg('set', 'view', S.view, [['chart', '图表'], ['table', '表格']])}</div>
    <div class="trend-top"><span class="trend-v">${fmt(total)}</span><span class="sub">${drRange('trend').label}${name}</span>${total0 ? `<span class="mut small">上一周期 ${fmt(total0)}，${signed((total - total0) / total0 * 100, 1, '%')}</span>` : ''}</div>
    ${S.view === 'table' ? table() : `<div class="chart" data-chart></div><div class="legend" style="padding:0 16px 14px"><span><i class="lk"></i>当前周期</span>${pv.length > 1 ? '<span><i class="lk dash"></i>上一周期</span>' : ''}</div>`}</div>`;
}

/* 最近调用 */
function recentTable(rows, admin) {
  if (!rows.length) return '<div class="empty">还没有调用记录</div>';
  return `<div class="tbl-wrap"><table class="tbl"><thead><tr><th>模型 / 请求</th>${admin ? '<th>用户 / 密钥</th><th>渠道</th>' : '<th>密钥</th>'}<th>时间</th><th class="num">token</th><th class="num">首字</th><th class="num">输出速度</th><th class="num">花费</th><th>状态</th><th></th></tr></thead><tbody>${rows.map(l => `<tr class="click" tabindex="0" data-act="openOv" data-t="log" data-id="${l.id}">
    <td class="cell2"><b class="mono">${h(l.model)}</b><small>${streamLabel(l.stream)} · ${l.id}</small></td>
    ${admin ? `<td class="cell2"><b>${h(l.user)}</b><small>${h(l.key)}</small></td><td>${l.ch ? h(chName(l.ch)) : '<span class="mut">未转发</span>'}</td>` : `<td>${h(l.key)}</td>`}
    <td class="mono">${hms(l.t)}</td><td class="num">${tok(l.tin + l.tout + l.tcache + (l.tcw || 0))}</td><td class="num">${dur(l.ttfb)}</td><td class="num">${l.tps ? l.tps.toFixed(1) : '<span class="mut">—</span>'}</td><td class="num">${cost4(l.cost)}</td><td>${logSt(l)}</td><td class="act mut">${ic('chev', 14)}</td></tr>`).join('')}</tbody></table></div>`;
}
const quick = (title, sub, links) => `<div class="quick"><div class="quick-i">${ic('zap', 18)}</div><div class="sp"><b>${title}</b><span class="sub">${sub}</span></div>${links.map(([t, href, i]) => `<a class="btn ghost" href="${href}">${ic(i)}${t}${ic('chev', 14)}</a>`).join('')}</div>`;

/* ---------- 管理员：概览 ---------- */
function sparkLine(vals, w, hh) {
  const p = 4, mn = Math.min(...vals), mx = Math.max(...vals);
  const pts = vals.map((v, i) => [p + i * (w - 2 * p) / (vals.length - 1), hh - p - (mx === mn ? 0.5 : (v - mn) / (mx - mn)) * (hh - 2 * p)]);
  const e = pts[pts.length - 1];
  return `<svg class="spark" viewBox="0 0 ${w} ${hh}" width="100%" height="${hh}" preserveAspectRatio="none" aria-hidden="true"><polyline class="ln" points="${pts.map(q => q[0].toFixed(1) + ',' + q[1].toFixed(1)).join(' ')}" vector-effect="non-scaling-stroke"/></svg>`;
}
function pOverview() {
  const base = drDays('trend'), n = base.length, i0 = DAYS.indexOf(base[0]);
  const cur = scopeDays(base, 1), prev = scopeDays(DAYS.slice(Math.max(0, i0 - n), i0), 1);
  const kpi = periodKpi(cur, prev), cost = kpi.c.cost, req = kpi.c.req;
  const trend = trendCard(cur, prev, '当前周期对比上一周期');
  /* 实时 */
  const now = REALTIME[REALTIME.length - 1], cap = sum(CHANNELS.filter(chUsable), c => c.concurrency), peak = Math.max(...REALTIME.map(x => x.qps));
  /* 渠道健康：有问题的排前面 */
  const order = { down: 0, error: 0, cooldown: 1, degraded: 1, ok: 2, unknown: 3, sched: 3, off: 4 };
  const hrows = CHANNELS.map(c => ({ c, bs: healthOf([c.id]) })).sort((a, b) => order[chStatus(a.c)] - order[chStatus(b.c)] || (health24(a.bs) ?? 101) - (health24(b.bs) ?? 101));
  const all24 = health24(healthOf(CHANNELS.filter(chUsable).map(c => c.id)));
  /* 需要处理 */
  const bad = CHANNELS.filter(c => chUnhealthy(chStatus(c))), failedTask = TASKS.find(t => t.ok === false);
  const dot = (kind) => st(kind, '').replace(/>[^<]*<\/span>$/, '></span>');
  const todo = [
    ...bad.map(c => `<button data-act="openOv" data-t="channel" data-id="${c.id}">${dot(CH_ST[chStatus(c)][0])}<span class="sp cell2"><b>${h(c.name)}</b><small title="${h(c.reason)}">${h(c.reason)}</small></span>${ic('chev', 14)}</button>`),
    ...CHANNELS.filter(c => c.enabled && c.windowLimit && c.windowUsed / c.windowLimit >= 0.85).map(c => `<button data-act="openOv" data-t="channel" data-id="${c.id}">${dot('warning')}<span class="sp cell2"><b>${h(c.name)} 的 5 小时额度快用完了</b><small>已用 ${money(c.windowUsed)} / ${money(c.windowLimit)}，用完会暂停调度</small></span>${ic('chev', 14)}</button>`),
    ...USERS.filter(u => u.on && u.balance < 1).map(u => `<a href="#/admin/users">${dot('warning')}<span class="sp cell2"><b>${h(u.name)} 余额只剩 ${money(u.balance)}</b><small>再有请求会被拒绝，可以去充值</small></span>${ic('chev', 14)}</a>`),
    ...KEYS.filter(k => k.on && k.limit && k.used / k.limit >= 0.9).map(k => `<a href="#/admin/keys">${dot('warning')}<span class="sp cell2"><b>密钥「${h(k.name)}」额度用了 ${(k.used / k.limit * 100).toFixed(0)}%</b><small>${h(k.user)} · ${money(k.used)} / ${money(k.limit)}</small></span>${ic('chev', 14)}</a>`),
    ...(failedTask ? [`<a href="#/admin/tasks">${dot('critical')}<span class="sp cell2"><b>定时任务「${h(failedTask.name)}」失败</b><small>${h(failedTask.result)}</small></span>${ic('chev', 14)}</a>`] : []),
  ];
  /* 排行 */
  const by = S.rankBy, tokAllN = kpi.c.tok;
  const val = m => modelTotals(m.name, 'trend')[by];
  const fmt = by === 'cost' ? money : by === 'req' ? v => Math.round(v).toLocaleString('en-US') : tok;
  const top = (periodStats('trend').models||[]).map(row=>({name:row.model})).map(m => ({ name: m.name, q: m.name, v: val(m), tip: `<b>${h(m.name)}</b><hr><div class="r"><span>花费</span><span>${money(modelTotals(m.name, 'trend').cost)}</span></div><div class="r"><span>token</span><span>${tok(modelTotals(m.name, 'trend').tok)}</span></div><div class="r"><span>请求数</span><span>${Math.round(modelTotals(m.name, 'trend').req).toLocaleString('en-US')}</span></div>` })).sort((a, b) => b.v - a.v).slice(0, 7);
  const spenders = USERS.filter(u => u.month > 0).sort((a, b) => b.month - a.month).map(u => ({ name: u.name, q: u.name, v: u.month, tip: `<b>${h(u.name)}</b><hr><div class="r"><span>本月花费</span><span>${money(u.month)}</span></div><div class="r"><span>余额</span><span>${money(u.balance)}</span></div><div class="r"><span>密钥</span><span>${KEYS.filter(k => k.userId === u.id).length} 把</span></div>` }));
  const recent = LOGS.filter(l => S.recentKind === 'all' || l.kind === 'fail').slice(0, 8);
  return {
    t: '概览', sub: `欢迎回来，${h(me().name)}。所有渠道和用户的用量都在这里，花费按对用户的扣费计算。`,
    act: dateRange('trend') + `<a class="btn" href="#/admin/play">${ic('play', 14)}调试台</a>`,
    body: `<div class="stack">
      ${quick('所有模型，一个入口。', '接入上游渠道，给每个人发密钥，用量和花费统一结算。', [['管理渠道', '#/admin/channels', 'server'], ['模型与路由', '#/admin/models', 'route'], ['创建密钥', '#/admin/keys', 'key']])}
      <div class="grid g6">${kpi.tiles}</div>
      <div class="grid g21">
        ${trend}
        <div class="card"><div class="card-h"><h3>实时</h3><span class="mut small">最近 60 分钟</span><span class="sp"></span><span class="st st-good">${ST_IC.good}运行中</span></div>
          <div class="card-b">
            <div class="rt-top"><div><div class="sub small">当前每秒请求</div><div class="rt-v">${now.qps.toFixed(1)}</div></div><div class="mut small" style="text-align:right">峰值 ${peak.toFixed(1)}<br>过去 1 分钟 ${Math.round(now.qps * 60)} 次</div></div>
            <div class="rt-chart">${sparkLine(REALTIME.map(x => x.qps), 300, 56)}</div>
            <div class="rt-rows">
              <div><span class="sub">上游并发</span><div class="meter"><i style="width:${Math.min(100, (cap ? now.conc / cap * 100 : 0))}%"></i></div><span class="mono">${now.conc} / ${cap}</span></div>
              <div><span class="sub">排队中</span><span class="sp"></span><span class="mono">0</span></div>
              <div><span class="sub">输出速度</span><span class="sp"></span><span class="mono">${fmtTps(cur[cur.length - 1].tps)}</span></div>
              <div><span class="sub">可调度渠道</span><span class="sp"></span><span class="mono">${CHANNELS.filter(chUsable).length} / ${CHANNELS.length}</span></div>
              <div><span class="sub">上次探活</span><span class="sp"></span><span class="mono">${TASKS[0]?.last || '尚未执行'}</span></div>
            </div>
          </div></div>
      </div>
      <div class="grid g21">
        <div class="card"><div class="card-h"><h3>渠道健康</h3><span class="mut small">最近 24 小时 · ${CHANNELS.filter(chUsable).length} 个可调度渠道的可用率 ${all24 == null ? '—' : all24.toFixed(2) + '%'}</span><span class="sp"></span><a class="btn ghost sm" href="#/admin/channels">全部渠道${ic('chev', 14)}</a></div>
          <div class="hlist">${hrows.map(x => healthRow(x.c.name, `${h(x.c.cat)} · ${PROTO[x.c.proto]}${x.c.enabled ? '' : ' · 已停用'}`, x.bs, true, `data-act="openOv" data-t="channel" data-id="${x.c.id}"`, chSt(x.c))).join('')}</div>
          ${healthLegend(true)}</div>
        <div class="card"><div class="card-h"><h3>需要处理</h3><span class="mut small">${todo.length} 项</span></div>
          <div class="list" style="margin-top:8px">${todo.length ? todo.join('') : `<div>${st('good', '')}<span class="sp">现在没有需要处理的事情</span></div>`}</div></div>
      </div>
      <div class="grid g2">
        <div class="card"><div class="card-h"><h3>模型排行</h3><span class="mut small">${drRange('trend').label}，点一条看日志</span><span class="sp"></span>${seg('set', 'rankBy', by, [['cost', '花费'], ['tok', 'token'], ['req', '请求数']])}</div><div class="card-b">${rank(top, fmt)}</div></div>
        <div class="card"><div class="card-h"><h3>用户花费排行</h3><span class="mut small">本月，点一条看日志</span></div><div class="card-b">${rank(spenders, money)}</div></div>
      </div>
      <div class="card"><div class="card-h"><h3>最近调用</h3><span class="mut small">每一次请求都有迹可循</span><span class="sp"></span>${seg('set', 'recentKind', S.recentKind, [['all', '全部'], ['fail', '只看失败']])}<a class="btn ghost sm" href="#/admin/logs">全部日志${ic('chev', 14)}</a></div>
        <div style="margin-top:8px">${recentTable(recent, true)}</div></div>
    </div>`,
  };
}

/* ---------- 管理员：渠道 ---------- */
function chRows() {
  const q = S.chQuery.trim().toLowerCase(), f = S.chFilter;
  return CHANNELS.filter(c => {
    const stt = chStatus(c);
    const bound = chRoutes(c.id).map(r => r.model + ' ' + r.upstream_model).join(' ');
    return (f === 'all' || (f === 'ok' && stt === 'ok') || (f === 'bad' && chUnhealthy(stt)) || (f === 'off' && (stt === 'off' || stt === 'sched')))
      && (S.chCat === 'all' || c.cat === S.chCat)
      && (S.chProto === 'all' || c.proto === S.chProto)
      && (!q || (c.name + ' ' + c.url + ' ' + c.tags.join(' ') + ' ' + bound + ' ' + c.avail.join(' ')).toLowerCase().includes(q));
  });
}
function selectedChannelIds(rows = chRows()) {
  const selected = new Set(S.chSel);
  return rows.filter(c => selected.has(c.id)).map(c => c.id);
}
function channelsTable() {
  const all = chRows(), rows = pageSlice('channels', all), sel = new Set(S.chSel);
  if (!rows.length) return '<div class="empty">没有符合条件的渠道</div>';
  return `<div class="tbl-wrap"><table class="tbl"><thead><tr><th class="ck"><input type="checkbox" class="chk" data-act="chSelAll" ${all.every(c => sel.has(c.id)) ? 'checked' : ''} aria-label="全选当前筛选结果" title="全选当前筛选结果（所有页）"></th><th>渠道 / 协议</th><th>上线模型</th><th>密钥 / 并发</th><th>5 小时额度</th><th>健康与延迟</th><th>状态</th><th>启用</th><th></th></tr></thead><tbody>${rows.map(c => {
    const okKeys = c.keys.filter(upstreamKeyUsable).length, busy = S.testing.has(c.id), cs = chStats(c.id, 'channels'), px = proxyOf(c.proxy);
    const wpc = c.windowLimit ? c.windowUsed / c.windowLimit * 100 : 0;
    const routes = chRoutes(c.id), uniqModels = [...new Set(routes.map(r => r.model))];
    const availSet = new Set(c.avail);
    const offlineBound = c.avail.length ? [...new Set(routes.map(r => r.upstream_model).filter(up => !availSet.has(up)))].length : 0;
    const hb = healthOf([c.id]), h24 = health24(hb);
    const balNote = c.balanceSupported && c.balance ? `余额 ${c.balance}` : '';
    const policyTips = [];
    if (c.guard != null || c.limitGuard != null) policyTips.push(`独立防护（提示词：${guardOn(c) ? '开启' : '关闭'}，限额保护：${limitOn(c) ? '开启' : '关闭'}）`);
    if (c.clientLock) policyTips.push(`仅接受客户端：${clientName(c.clientLock)}`);
    if (c.upstreamClient) policyTips.push(`上游客户端：${clientName(c.upstreamClient)}`);
    const policyLabel = policyTips.length > 1
      ? `策略覆盖 ×${policyTips.length}`
      : (c.guard != null || c.limitGuard != null)
        ? '独立防护'
        : c.clientLock
          ? `限 ${clientName(c.clientLock)}`
          : c.upstreamClient
            ? `上游 ${clientName(c.upstreamClient)}`
            : '';
    const policyTag = policyTips.length ? `<div class="ch-policy-row"><span class="tag line" title="${h(policyTips.join(' · '))}">${h(policyLabel)}</span></div>` : '';
    return `<tr class="click ${c.enabled ? '' : 'dim'}" tabindex="0" data-act="openOv" data-t="channel" data-id="${c.id}">
      <td class="ck"><input type="checkbox" class="chk" data-act="chSel" data-id="${c.id}" ${sel.has(c.id) ? 'checked' : ''} aria-label="选择 ${h(c.name)}"></td>
      <td class="cell2"><b>${h(c.name)}</b><small class="mono">${h(c.url)}</small><div class="ch-meta"><span class="tag">${h(c.cat)}</span><span class="tag line">${PROTO[c.proto]}</span>${px ? `<span class="tag line" title="出站代理">${ic('link', 12)}&nbsp;${h(px.name)}${px.on ? '' : '（停用）'}</span>` : ''}</div></td>
      <td>${uniqModels.length
        ? `<button type="button" class="tag accent mono" data-act="openOnboard" data-id="${c.id}" title="${h(uniqModels.join('、'))}">已上线 ${uniqModels.length} 个</button>${c.avail.length ? `<div class="mut small" style="margin-top:3px">已发现 ${c.avail.length} 个${offlineBound ? ` · <span style="color:var(--warning)">${offlineBound} 个已下线</span>` : ''}</div>` : ''}`
        : c.avail.length
          ? `<button type="button" class="tag line mono" data-act="openOnboard" data-id="${c.id}">已发现 ${c.avail.length} 个 · 去上线</button>`
          : `<button type="button" class="btn sm ghost" data-act="openOnboard" data-id="${c.id}">未上线 · 导入</button>`}</td>
      <td>${okKeys < c.keys.length ? st('warning', okKeys + '/' + c.keys.length + ' 把可用') : `<span class="sub">${c.keys.length} 把密钥</span>`}<div class="mut small" style="margin-top:2px">并发 ${c.concurrency} · 成本 ×${c.mult}</div></td>
      <td>${c.windowLimit ? `<div class="quota"><div class="r"><span class="mono">${money(c.windowUsed)} <span class="mut">/ ${money(c.windowLimit)}</span></span>${wpc >= 85 ? st('warning', wpc.toFixed(0) + '%') : `<span class="mut">${wpc.toFixed(0)}%</span>`}</div><div class="meter" style="--mc:${wpc >= 85 ? 'var(--warning)' : 'var(--s1)'}"><i style="width:${Math.min(100, wpc)}%"></i></div></div>` : '<span class="mut">不限额度</span>'}${balNote ? `<div class="mut small" style="margin-top:3px">${h(balNote)}</div>` : ''}</td>
      <td><div class="hcell">${healthStrip(hb, true)}<span class="mono small">${h24 == null ? '—' : h24.toFixed(1) + '%'}</span></div><div class="mut small" style="margin-top:3px">${cs.succ == null ? '暂无调用' : `成功率 ${cs.succ.toFixed(1)}% · ${cs.n} 次`}${(cs.ttfb ?? c.ttfb) ? ` · 首字 ${dur(cs.ttfb ?? c.ttfb)}` : ''}</div></td>
      <td>${fw(`${chSt(c)}${chSchedLine(c) ? `<div class="mut small">${chSchedLine(c)}</div>` : ''}${policyTag}`, 116)}</td>
      <td>${sw(c.enabled, 'toggleCh', `data-id="${c.id}"`, '启用 ' + c.name)}</td>
      <td class="act"><button class="btn sm" data-act="test" data-id="${c.id}" ${busy ? 'disabled' : ''}>${busyLbl(busy, '测试', '测试中')}</button><button class="btn sm" data-act="openOnboard" data-id="${c.id}">上线模型</button><button class="btn sm ghost" data-act="copyCh" data-id="${c.id}">复制</button><button type="button" class="btn sm ghost danger" data-act="chDel" data-id="${c.id}" aria-label="删除渠道 ${h(c.name)}">删除</button></td></tr>`;
  }).join('')}</tbody></table></div>${pager('channels', all.length)}`;
}
function pChannels() {
  TABLE = channelsTable;
  const n = s => CHANNELS.filter(c => s.includes(chStatus(c))).length;
  const cats = [...new Set(CHANNELS.map(c => c.cat))];
  const probeJob = TASKS.find(t => t.id === 'channel_health');
  const probeHint = probeJob ? (probeJob.on ? `${probeJob.every} · ${S.sw.alertDown ? '发通知' : '不发通知'}` : '已关闭定时探测') : '探测设置';
  const syncJob = TASKS.find(t => t.id === 'model_refresh');
  const syncPrune = Boolean(D.settings.site?.model_refresh_prune);
  const syncHint = syncJob ? (syncJob.on ? `${syncJob.every} · ${syncPrune ? '自动剔除已下线' : '仅更新清单'}` : '已关闭定时同步') : '模型同步设置';
  return {
    t: '渠道', sub: '上游服务和它们的密钥。模型怎么分配到渠道，在「模型与路由」里设置；代理在「代理」里统一维护。',
    act: `<button class="btn" data-act="openOv" data-t="modelSyncSettings" title="${h(syncHint)}">${ic('refresh')}模型同步</button><button class="btn" data-act="openOv" data-t="probeSettings" title="${h(probeHint)}">${ic('sliders')}探测设置</button><button class="btn" data-act="testAll">${ic('zap')}全部测试</button><button class="btn primary" data-act="openOv" data-t="channel" data-id="new">${ic('plus')}添加渠道</button>`,
    body: `<div class="bar">${seg('set', 'chFilter', S.chFilter, [['all', `全部 ${CHANNELS.length}`], ['ok', `正常 ${n(['ok'])}`], ['bad', `异常 ${CHANNELS.filter(c => chUnhealthy(chStatus(c))).length}`], ['off', `已停用 ${n(['off', 'sched'])}`]])}
        <select class="sel sel-sm" data-sel="chCat" aria-label="按类别筛选"><option value="all">全部类别</option>${cats.map(c => `<option ${c === S.chCat ? 'selected' : ''}>${h(c)}</option>`).join('')}</select>
        <select class="sel sel-sm" data-sel="chProto" aria-label="按协议筛选"><option value="all">全部协议</option>${Object.entries(PROTO).map(([k, v]) => `<option value="${k}" ${k === S.chProto ? 'selected' : ''}>${h(v)}</option>`).join('')}</select>
        <span class="sp"></span>${dateRange('channels')}${search('chQuery', '搜索渠道、地址、标签或模型')}</div>
      <div class="card" id="tbl">${channelsTable()}</div>`,
  };
}

/* ---------- 管理员：模型与路由 ---------- */
function ensureRouteEdit(m) {
  if (!m) { S.routeEditModel = ''; S.routeEdit = null; S.routeDirty = false; return []; }
  if (S.routeEditModel !== m.name || !S.routeEdit) {
    S.routeEditModel = m.name;
    S.routeEdit = (m.routes || []).map(tier => tier.map(r => ({ channel_id: r.channel_id, upstream_model: r.upstream_model, weight: r.weight })));
    S.routeDirty = false;
  }
  return S.routeEdit;
}
function modelListItems(activeName) {
  const flt = S.modelListFilter || 'all';
  const q = (S.modelListQuery || '').trim().toLowerCase();
  const filtered = MODELS.filter(x => {
    const isImg = Boolean(x.raw.config?.image_generation);
    const hopCount = (x.routes || []).flat().length;
    if (flt === 'text' && isImg) return false;
    if (flt === 'image' && !isImg) return false;
    if (flt === 'noroute' && hopCount > 0) return false;
    if (flt === 'off' && x.enabled) return false;
    return !q || x.name.toLowerCase().includes(q) || groupOf(x).name.toLowerCase().includes(q);
  });
  if (!filtered.length) return '<div class="empty">没有匹配的模型</div>';
  return filtered.map(x => {
    const isImg = Boolean(x.raw.config?.image_generation);
    const hopCount = (x.routes || []).flat().length;
    const badge = !x.enabled ? st('off', '已停用') : hopCount ? `<span class="tag line">${hopCount} 线路</span>` : st('warning', '无路由');
    return `<button data-act="pickModel" data-id="${h(x.name)}" class="${x.name === activeName ? 'on' : ''}"${x.name === activeName ? ' aria-current="true"' : ''}>
      <div class="n-row"><span class="n">${h(x.name)}</span>${isImg ? '<span class="tag accent">生图</span>' : ''}${x.raw.config?.listed===false?'<span class="tag">仅直调</span>':''}${badge}</div>
      <div class="m"><span>${isImg?imageStartingPrice(x):x.p[0] && groupOf(x).rate ? '输入 ' + money(priceOf(x, 0)) + ' · 输出 ' + money(priceOf(x, 1)) : '免费 / 不计费'}</span><span>${h(groupOf(x).name)} ×${groupOf(x).rate}</span></div>
    </button>`;
  }).join('');
}
function pModels() {
  if (!MODELS.length) return {
    t: '模型与路由', sub: '对外的模型名、标价、所属定价分组，以及每个模型按什么顺序走哪些渠道。',
    act: `${CHANNELS.length ? `<button class="btn" data-act="openOnboard">${ic('layers')}从渠道批量导入</button>` : ''}<button class="btn primary" data-act="openOv" data-t="model" data-id="new">${ic('plus')}添加模型</button>`,
    body: '<div class="card"><div class="empty">还没有模型。可从渠道批量导入，或点击右上角「添加模型」创建公开模型与路由。</div></div>',
  };
  const m = MODELS.find(x => x.name === S.model) || MODELS[0], lim = MODEL_LIMIT[m.name], g = groupOf(m);
  const imgProvider = m.raw.config?.image_generation?.provider || '';
  const price = v => cost4(v);
  const draft = ensureRouteEdit(m);
  const allUsed = new Set(draft.flat().map(r => r.channel_id));
  const tiers = draft.map((tier, ti) => {
    const tw = sum(tier.filter(r => {
      const ch = chan(r.channel_id);
      return r.weight > 0 && ch && (!imgProvider || ch.proto === imgProvider) && chUsable(ch);
    }), r => Number(r.weight) || 0);
    return (ti ? `<div class="tier-link">${ic('down', 14)}上一层不可用且符合安全重试条件时，才用下一层</div>` : '') +
      `<div class="tier" data-tier="${ti}"><div class="tier-h"><span class="tier-n">${ti + 1}</span><b>优先级 ${ti + 1}</b><span class="mut">${tier.length > 1 ? '层内按权重分流' : tier.length === 1 ? '单渠道' : '空层'}</span><span class="sp"></span>
        <button type="button" class="btn sm" data-act="rtAddRow" data-i="${ti}">${ic('plus', 14)}添加渠道</button>
        <button type="button" class="btn sm ghost" data-act="rtMoveTier" data-i="${ti}" data-d="-1" ${ti === 0 ? 'disabled' : ''}>上移</button>
        <button type="button" class="btn sm ghost" data-act="rtMoveTier" data-i="${ti}" data-d="1" ${ti === draft.length - 1 ? 'disabled' : ''}>下移</button>
        <button type="button" class="btn sm ghost danger" data-act="rtDelTier" data-i="${ti}">删除层</button>
      </div>${tier.length ? tier.map((r, ri) => {
        const c = chan(r.channel_id);
        const protoBad = Boolean(imgProvider && c && c.proto !== imgProvider);
        const ok = !!c && !protoBad && chUsable(c) && Number(r.weight) > 0;
        const cs = c ? chStats(c.id) : { n: 0 };
        const pc = ok && tw ? Number(r.weight) / tw * 100 : 0;
        const choices = CHANNELS.filter(ch => ch.id === r.channel_id || !allUsed.has(ch.id));
        const listId = `rt-up-${ti}-${ri}`;
        const avail = c ? [...new Set([...(c.avail || []), ...(r.upstream_model ? [r.upstream_model] : [])])] : [];
        return `<div class="hop-edit ${ok ? '' : 'off'}" data-hop="${ri}">
          <div class="hop-cell"><span class="hop-lbl">渠道</span><select class="sel" data-rt="${ti}.${ri}.channel_id" aria-label="优先级 ${ti + 1} 渠道">${c ? '' : `<option value="${h(r.channel_id)}" selected>已删除渠道</option>`}${choices.map(ch => {
            const chBad = Boolean(imgProvider && ch.proto !== imgProvider);
            return `<option value="${ch.id}" ${ch.id === r.channel_id ? 'selected' : ''} ${chBad && ch.id !== r.channel_id ? 'disabled' : ''}>${h(ch.name)}${ch.enabled ? '' : '（已停用）'}${chBad ? '（协议不兼容）' : ''}</option>`;
          }).join('')}</select>
            <div class="mut small hop-meta">${c ? `${protoBad ? st('critical', '协议不兼容') : chSt(c)}<span>· ${PROTO[c.proto] || c.proto} · 并发 ${c.concurrency}${cs.n ? ' · ' + cs.n + ' 次调用' : ''}</span><button type="button" class="hop-link" data-act="openOv" data-t="channel" data-id="${c.id}">编辑渠道</button>` : '渠道不存在，请更换或移除'}</div></div>
          <div class="hop-cell"><span class="hop-lbl">上游模型 ID</span><input class="inp mono" data-rt="${ti}.${ri}.upstream_model" value="${h(r.upstream_model)}" data-list="${listId}" autocomplete="off" role="combobox" aria-expanded="false" placeholder="${avail.length ? '选择或输入上游模型 ID' : '输入上游模型 ID'}" aria-label="上游模型名"><datalist id="${listId}">${avail.map(n => `<option value="${h(n)}">`).join('')}</datalist></div>
          <div class="hop-cell hop-weight"><span class="hop-lbl">权重</span><input class="inp mono wbox" data-rt="${ti}.${ri}.weight" type="number" min="0" max="100000" value="${r.weight}" aria-label="${c ? h(c.name) : '渠道'} 权重"></div>
          <div class="meter"><i style="width:${pc}%"></i></div>
          <div class="pct">${ok ? pc.toFixed(0) + '%' : '跳过'}</div>
          <div class="hop-rm"><button type="button" class="btn sm ghost danger" data-act="rtDelRow" data-i="${ti}" data-j="${ri}">移除</button></div>
        </div>`;
      }).join('') : '<div class="hop-edit"><span class="mut small">本层暂无渠道，点击右上角「添加渠道」或删除空层。</span></div>'}</div>`;
  }).join('');
  const labels = ['输入', '输出', '缓存读取', '缓存写入'];
  const activeHops = draft.flat().filter(r => {
    const ch = chan(r.channel_id);
    return r.weight > 0 && ch && (!imgProvider || ch.proto === imgProvider) && chUsable(ch);
  }).length;
  const upstreamSet = model => JSON.stringify([...new Set(model.routes.flat().map(route=>route.upstream_model))].sort());
  const aliases = m.enabled && m.raw.config?.listed!==false && m.routes.length ? MODELS.filter(other=>other!==m && other.enabled && other.raw.config?.listed!==false && upstreamSet(other)===upstreamSet(m)) : [];
  const flt = S.modelListFilter || 'all';
  const descHtml = !m.desc ? '' : (m.desc.includes('\n') || m.desc.length > 120)
    ? `<div style="margin-top:8px">${modelInstructions(m)}</div>`
    : `<p class="sub model-description" style="margin:6px 0 0">${h(m.desc)}</p>`;
  return {
    t: '模型与路由', sub: '对外的模型名、标价、所属定价分组，以及每个模型按什么顺序走哪些渠道。',
    act: `<a class="btn" href="#/admin/groups">${ic('layers')}定价分组</a>${CHANNELS.length ? `<button class="btn" data-act="openOnboard">${ic('layers')}从渠道批量导入</button>` : ''}<button class="btn primary" data-act="openOv" data-t="model" data-id="new">${ic('plus')}添加模型</button>`,
    body: `<div class="split">
      <div class="card mlist">
        <div class="mlist-top">
          <div class="search">${ic('search', 15)}<input class="inp" data-mlist-q="1" value="${h(S.modelListQuery)}" placeholder="筛选 ${MODELS.length} 个模型…" aria-label="筛选模型"></div>
          <div class="mlist-filters" role="group" aria-label="按模型条件筛选">${[['all', '全部'], ['text', '文本'], ['image', '生图'], ['noroute', '无路由'], ['off', '已停用']].map(([k, lbl]) => `<button type="button" class="btn sm ghost${flt === k ? ' on' : ''}" data-act="setModelFilter" data-v="${k}">${lbl}</button>`).join('')}</div>
        </div>
        <div class="mlist-items" id="mlist-items">${modelListItems(m.name)}</div>
      </div>
      <div class="card">
        <div class="sec"><div style="display:flex;gap:12px;align-items:flex-start"><div style="flex:1;min-width:0"><div style="display:flex;align-items:center;gap:10px;flex-wrap:wrap"><h2 class="mono" style="font-size:19px">${h(m.name)}</h2>${!m.enabled ? st('off', '已停用') : activeHops ? st('good', `${activeHops} 条可用线路`) : st('warning', '暂无可用线路')}</div>${descHtml}<div class="tags" style="margin-top:10px">${m.caps.map(c => `<span class="tag">${c}</span>`).join('')}<span class="tag line">并发上限 ${lim}</span><span class="tag line">分组 ${h(g.name)} ×${g.rate}</span>${m.upstreamClient ? `<span class="tag accent">上游客户端 ${h(clientName(m.upstreamClient))}</span>` : ''}</div></div><div class="model-head-act"><button type="button" class="btn" data-act="testModel" data-id="${h(m.name)}">${ic('play', 14)}调试</button><button type="button" class="btn" data-act="openOv" data-t="model" data-id="${h(m.name)}">编辑</button><button type="button" class="btn ghost danger" data-act="modelDel" data-id="${h(m.name)}">删除</button></div></div></div>
        ${modelHealthSection(m.name)}
        <div class="sec"><div class="sec-t">计费与倍率</div>
          <div class="fgrid" style="margin-bottom:14px">
            ${field('所属定价分组', `<select class="sel" data-mgroup="1" aria-label="所属定价分组">${GROUPS.map(x => `<option ${x.name === m.group ? 'selected' : ''} value="${h(x.name)}">${h(x.name)}（×${x.rate}）</option>`).join('')}</select>`, '分组里的模型共用一个售价倍率，可在「<a class="lnk" href="#/admin/groups">定价分组</a>」统一调整')}
            <div class="field"><span class="flabel">计价公式</span><div class="kv" style="padding:7px 12px"><b style="font-size:14px">实际价格 = 标价 × ${g.rate}</b>${g.rate === 0 ? '<span>当前分组免计费</span>' : '<span>修改分组或倍率立即对新请求生效</span>'}</div></div>
          </div>
          ${m.raw.config?.image_generation?imagePriceTable(m):`<table class="tbl"><thead><tr><th>美元 / 百万 token</th>${labels.map(l => `<th class="num">${l}</th>`).join('')}</tr></thead><tbody>
            <tr><td class="sub">模型标价</td>${m.p.map(v => `<td class="num">${price(v)}</td>`).join('')}</tr>
            <tr><td><b>用户实付价</b> <span class="mut small">×${g.rate}</span></td>${m.p.map((v, i) => `<td class="num"><b>${price(priceOf(m, i))}</b></td>`).join('')}</tr>
          </tbody></table>`}</div>
        <div class="sec"><div class="setrow"><div class="t"><b>在用户模型目录展示</b><small>隐藏后不出现在模型列表；已知模型名的请求仍按原权限和价格处理。</small></div>${sw(m.raw.config?.listed!==false,'modelListed',`data-id="${h(m.name)}"`,'在用户模型目录展示')}</div>
          ${aliases.length?`<form class="bar" data-form="mergeModelRoutes" data-target="${h(m.name)}"><label>相同上游模型 <select class="sel" name="source">${aliases.map(other=>`<option value="${h(other.name)}">${h(other.name)}</option>`).join('')}</select></label><button class="btn sm" ${S.routeDirty?'disabled':''}>${ic('layers',14)}合并到当前模型</button></form>`:''}</div>
        <div class="sec"><div class="sec-t">负载均衡与故障转移路由</div>
          <p class="sub small" style="margin-bottom:12px">请求从优先级 1 开始，同层按权重直接分流（权重为 0 时跳过）。只有符合协议能力、请求发送状态和计费约束时才会重试下一层；开始输出后不再切换渠道。</p>
          ${tiers ? `<div class="hop-edit head"><span>渠道</span><span>上游模型名</span><span>权重</span><span>分流占比</span><span></span><span></span></div>${tiers}` : '<div class="empty" style="border:1px dashed var(--line-2);border-radius:var(--r);background:var(--wash)">这个模型还没有配置路由。点击下方「添加优先级 1」选择渠道并填写上游模型名即可上线。</div>'}
          <div id="route-dirty-bar" class="${S.routeDirty ? 'dirty-bar' : ''}" style="margin-top:12px;display:flex;gap:8px;flex-wrap:wrap;align-items:center">
            <button type="button" class="btn sm" data-act="rtAddTier">${ic('plus', 14)}${draft.length ? `添加备用层（优先级 ${draft.length + 1}）` : '添加优先级 1'}</button>
            <span class="sp"></span>
            <span id="route-dirty-actions" style="display:inline-flex;gap:8px;align-items:center;flex-wrap:wrap">${S.routeDirty ? '<span class="sub small" style="font-weight:600;color:var(--accent)">路由有未保存的修改</span><button type="button" class="btn sm" data-act="rtReset">还原</button><button type="button" class="btn sm primary" data-act="rtSave">保存路由</button>' : ''}</span>
          </div></div>
      </div></div>`,
  };
}

/* ---------- 管理员：定价分组 ---------- */
function pGroups() {
  const rows = GROUPS.map(g => ({ g, ms: MODELS.filter(m => m.group === g.name) }));
  return {
    t: '定价分组', sub: '按分组批量设置模型售价倍率，不影响路由与负载。实际价格 = 模型标价 × 分组倍率，所有用户一视同仁。',
    act: `<button class="btn primary" data-act="openOv" data-t="group" data-id="new">${ic('plus')}添加分组</button>`,
    body: `<div class="stack">
      <div class="card"><div class="tbl-wrap"><table class="tbl"><thead><tr><th>分组</th><th>倍率</th><th>模型</th><th class="num">模型数</th><th>价格示例</th><th class="num">近 30 天花费</th><th></th></tr></thead><tbody>${rows.map(({ g, ms }) => {
        const ex = ms[0];
        return `<tr><td class="cell2"><b>${h(g.name)}</b><small>${h(g.note)}</small></td>
          <td><div class="rate"><span class="mut">×</span><input class="inp mono" value="${g.rate}" data-grate="${h(g.name)}" ${g.name==='default'?'readonly':''} inputmode="decimal" aria-label="${h(g.name)} 的倍率">${g.rate === 0 ? '<span class="tag">不计费</span>' : g.rate < 1 ? '<span class="tag">优惠</span>' : g.rate > 1 ? '<span class="tag">加价</span>' : ''}</div></td>
          <td><div class="tags wrap">${ms.length ? ms.map(m => `<span class="tag mono">${h(m.name)}</span>`).join('') : '<span class="mut">还没有模型</span>'}</div></td>
          <td class="num">${ms.length}</td>
          <td class="sub">${ex?.raw.config?.image_generation?`<span class="mono">${h(ex.name)}</span>：${imageStartingPrice(ex)}`:ex ? `<span class="mono">${h(ex.name)}</span>：${money(ex.p[0])} / ${money(ex.p[1])} → <b>${g.rate ? money(ex.p[0] * g.rate) + ' / ' + money(ex.p[1] * g.rate) : '不计费'}</b>` : '<span class="mut">—</span>'}</td>
          <td class="num">${money(g.spent || 0)}</td>
          <td class="act"><button class="btn sm" data-act="openOv" data-t="group" data-id="${h(g.name)}">编辑</button><button class="btn sm ghost danger" data-act="groupDel" data-id="${h(g.name)}" ${g.name==='default'?'disabled title="默认分组不能删除"':''}>删除</button></td></tr>`;
      }).join('')}</tbody></table></div></div>
      <div class="card"><div class="card-h"><h3>怎么算</h3></div><div class="card-b sub small" style="display:grid;gap:6px">
        <div>1. 每个模型有自己的标价（对话按 token，生图按图片规格与张数），在「模型与路由」里设置。</div>
        <div>2. 每个模型属于一个定价分组（默认 default ×1），一次请求的费用 = 计费用量 × 对应标价 × 分组倍率。倍率填 0 表示这组模型不计费。</div>
        <div>3. 改倍率对之后的请求立即生效；已经产生的调用日志记录的是当时的倍率，不会被改写。</div>
        <div class="mut">用户不再分组：想给某个人优惠，直接给他多充一点余额；想限制某个人能用的模型，在他的密钥上设置。</div>
      </div></div>
    </div>`,
  };
}

/* ---------- 管理员：用户 ---------- */
function usersTable() {
  const q = S.userQuery.trim().toLowerCase();
  const rows = USERS.filter(u => !q || (u.name + u.email).toLowerCase().includes(q));
  if (!rows.length) return '<div class="empty">没有符合条件的用户</div>';
  return `<div class="tbl-wrap"><table class="tbl"><thead><tr><th>用户</th><th class="num">余额</th><th class="num">本月花费</th><th class="num">请求数</th><th class="num">token</th><th class="num">并发 / 上限</th><th class="num">密钥</th><th>最近调用</th><th>状态</th><th></th></tr></thead><tbody>${pageSlice('users', rows).map(u => {
    const us = userStats(u.id);
    return `<tr class="${u.on ? '' : 'dim'}">
    <td><div class="who"><div class="avatar">${h(u.name[0])}</div><div class="cell2"><b>${h(u.name)}</b><small>${h(u.email)}${u.roleCode === 'admin' ? ' · 管理员' : ''}</small></div></div></td>
    
    <td class="num">${money(u.balance)}</td><td class="num">${money(us.month)}</td>
    <td class="num">${us.n}<div class="mut small">${us.n ? (us.ok / us.n * 100).toFixed(0) + '% 成功' : '—'}</div></td>
    <td class="num">${tok(tokAll(us.tok))}<div class="mut small">${us.tps ? us.tps.toFixed(0) + ' tok/s' : ''}</div></td>
    <td class="num">${u.concurrency}<div class="mut small">占用 ${us.conc}</div></td>
    <td class="num">${KEYS.filter(k => k.userId === u.id).length}</td><td class="sub">${u.last}</td>
    <td>${!u.on ? st('off', '已禁用') : u.balance < 1 ? st('warning', '余额偏低') : st('good', '正常')}</td>
    <td class="act"><button class="btn sm" data-act="openOv" data-t="topup" data-id="${u.id}">充值</button><button class="btn sm ghost" data-act="toggleUser" data-id="${u.id}">${u.on ? '禁用' : '启用'}</button></td></tr>`;
  }).join('')}</tbody></table></div>${pager('users', rows.length)}`;
}
function pUsers() {
  TABLE = usersTable;
  return {
    t: '用户', sub: '由管理员创建账号并充值。余额用完后，该用户的请求会被拒绝。',
    act: `<button class="btn" data-act="openBulkTopup">${ic('wallet')}全员充值</button><button class="btn primary" data-act="todo" data-todo="user">${ic('plus')}添加用户</button>`,
    body: `<div class="bar">${search('userQuery', '搜索用户名或邮箱')}</div><div class="card" id="tbl">${usersTable()}</div>`,
  };
}

/* ---------- 密钥（两种视角共用） ---------- */
function keysTable() {
  const admin = S.role === 'admin', q = S.keyQuery.trim().toLowerCase();
  const rows = KEYS.filter(k => (admin || k.userId === ME) && (!q || (k.name + k.user + k.prefix).toLowerCase().includes(q)));
  if (!rows.length) return '<div class="empty">还没有密钥</div>';
  return `<div class="tbl-wrap"><table class="tbl"><thead><tr><th>名称</th><th>密钥</th>${admin ? '<th>用户</th>' : ''}<th>可用模型</th><th>额度</th><th>限流</th><th class="num">并发</th><th class="num">请求数</th><th>过期</th><th>最近使用</th><th>启用</th><th></th></tr></thead><tbody>${pageSlice('keys', rows).map(k => {
    const pc = k.limit ? Math.min(100, k.used / k.limit * 100) : 0, ks = keyStats(k.id, 'keys');
    const mc = pc >= 90 ? 'var(--critical)' : pc >= 75 ? 'var(--warning)' : 'var(--s1)';
    return `<tr class="${k.on ? '' : 'dim'}"><td class="cell2"><b>${h(k.name)}</b><small>${k.ip ? '限 ' + h(k.ip) : '不限来源'}</small></td>
      <td><div class="keyval"><span class="mono" title="点击右侧按钮复制完整密钥">${h(keyMask(k))}</span><button type="button" class="btn sm ghost" data-act="copyKey" data-id="${k.id}" title="复制完整密钥">${ic('copy', 14)}复制</button></div></td>
      ${admin ? `<td>${h(k.user)}</td>` : ''}
      <td class="sub">${h(k.models)}</td>
      <td><div class="quota"><div class="r"><span class="mono">${money(k.used)} <span class="mut">/ ${k.limit ? money(k.limit) : '不限'}</span></span>${k.limit ? (pc >= 90 ? st('critical', pc.toFixed(0) + '%') : pc >= 75 ? st('warning', pc.toFixed(0) + '%') : `<span class="mut">${pc.toFixed(0)}%</span>`) : ''}</div>${k.limit ? `<div class="meter" style="--mc:${mc}"><i style="width:${pc}%"></i></div>` : ''}</div></td>
      <td class="sub">${k.rpm} 次/分</td><td class="num">${k.conc || '<span class="mut">跟随用户</span>'}</td>
      <td class="num">${ks.n}<div class="mut small">${ks.n ? (ks.ok / ks.n * 100).toFixed(0) + '% 成功' : ''}</div></td>
      <td class="sub">${k.exp}</td><td class="sub">${k.last}</td>
      <td>${sw(k.on, 'toggleKey', `data-id="${k.id}"`, '启用 ' + k.name)}</td>
      <td class="act"><button class="btn sm ghost" data-act="openOv" data-t="editKey" data-id="${k.id}">编辑</button><button class="btn sm ghost" data-act="resetKey" data-id="${k.id}">重置</button><button class="btn sm ghost danger" data-act="askRevoke" data-id="${k.id}">撤销</button></td></tr>`;
  }).join('')}</tbody></table></div>${pager('keys', rows.length)}`;
}

/* ---------- 用户：模型（详情、价格、线路） ---------- */
function pModelsUser(){return publicModelsPage();}

function pKeys() {
  TABLE = keysTable;
  const admin = S.role === 'admin';
  return {
    t: admin ? '密钥' : '我的密钥', sub: admin ? '发给用户或应用的平台密钥，和上游密钥互相独立。' : '每个客户端用一把单独的密钥，丢了可以只撤销那一把。',
    act: `<button class="btn primary" data-act="openOv" data-t="newKey">${ic('plus')}创建密钥</button>`,
    body: `<div class="bar">${search('keyQuery', admin ? '搜索名称、用户或前缀' : '搜索名称或前缀')}<span class="sp"></span>${dateRange('keys')}</div><div class="card" id="tbl">${keysTable()}</div>`,
  };
}

/* ---------- 调用日志（两种视角共用） ---------- */
function logRows() {
  const admin = S.role === 'admin', q = S.logQuery.trim().toLowerCase(), f = S.logFilter;
  return LOGS.filter(l => (admin || l.userId === ME) && drMatch(l.t, 'logs')
    && (f === 'all' || f==='ok'&&l.status==='succeeded' || l.kind === f || (f==='review_pending' && l.status==='uncertain' && !l.raw.reviewed_at) || (f==='review_confirmed' && !!l.raw.reviewed_at) || (f === 'slow' && l.tps > 0 && l.tps < 20) || (f === 'cache' && l.cacheHit > 0) || (f === 'guard' && l.guard))
    && (S.logModel === 'all' || l.model === S.logModel)
    && (S.logStream === 'all' || String(l.stream)===S.logStream)
    && (!admin || S.logCh === 'all' || l.attempts.some(a=>a.ch===S.logCh))
    && (!q || (l.id + ' ' + l.model + ' ' + (l.reasoningEffort || '') + ' ' + l.user + ' ' + l.key + ' ' + l.ip + ' ' + l.region + ' ' + l.client + ' ' + l.ua + ' ' + l.err + ' ' + (admin && l.ch ? chName(l.ch) : '')).toLowerCase().includes(q)));
}
const reasoningLabel = level => level ? `<span class="tag line mono">${h(level)}</span>` : '<span class="mut">—</span>';
function logsTable() {
  const admin = S.role === 'admin', all = logRows(), rows = pageSlice('logs', all);
  if (!rows.length) return `<div class="empty">${drRange('logs').label}内没有符合条件的记录${S.logQuery ? '，<button class="btn sm ghost" data-act="clearLogQuery">清除搜索词</button>' : ''}</div>`;
  const okN = all.filter(l => l.status === 'succeeded').length, tk = tokOf(all);
  const tps = tpsOf(all), p95t = pct(all.filter(l => l.status === 'succeeded').map(l => l.ttfb * 1000), 0.95);
  return `<div class="sumline">
      <span>${drRange('logs').label}</span><span><b>${all.length}</b> 条</span>
      <span>成功 <b>${(okN / all.length * 100).toFixed(1)}%</b></span>
      <span>花费 <b>${money(sum(all, l => l.cost))}</b></span>
      <span>token <b>${tok(tokAll(tk))}</b> <span class="mut">(输入 ${tok(tk.tin)} · 输出 ${tok(tk.tout)}，其中推理 ${tok(tk.treason)} · 缓存读 ${tok(tk.tcache)} · 缓存写 ${tok(tk.tcw)})</span></span>
      <span>缓存命中 <b>${cacheRate(tk).toFixed(1)}%</b></span>
      <span>平均输出 <b>${fmtTps(tps)}</b></span>
      <span>P95 首字 <b>${p95t ? Math.round(p95t) + ' ms' : '—'}</b></span>
    </div>
    <div class="tbl-wrap"><table class="tbl"><thead><tr>
      <th>时间</th><th>${admin ? '用户 / 密钥' : '密钥'}</th><th>模型</th><th>推理级别</th><th>响应方式</th>${admin ? '<th>渠道</th>' : ''}<th title="访问本站的客户端 IP；上游出口由渠道代理及其分流规则决定">来源 IP</th><th>客户端</th>
      <th class="num">输入</th><th class="num">输出</th><th class="num">缓存读 / 写</th><th class="num">缓存命中</th><th class="num">输出速度</th><th class="num">花费</th><th class="num">首字</th><th class="num">总耗时</th><th>状态</th></tr></thead><tbody>${rows.map(l => `<tr class="click" tabindex="0" data-act="openOv" data-t="log" data-id="${l.id}">
    <td class="mono">${mmdd(l.t)} ${hms(l.t)}</td><td class="cell2">${admin ? `<b>${h(l.user)}</b><small>${h(l.key)}</small>` : h(l.key)}</td><td class="mono">${h(l.model)}</td>
    <td>${reasoningLabel(l.reasoningEffort)}</td>
    <td>${streamLabel(l.stream)}</td>${admin ? `<td>${l.ch ? h(chName(l.ch)) : '<span class="mut">未转发</span>'}</td>` : ''}
    <td class="mono" title="${h(l.region ? 'IP 归属地（大致位置）：' + l.region : l.ip)}">${h(l.ip) || '<span class="mut">未记录</span>'}${l.ip ? `<div class="mut small">${h(logRegion(l))}</div>` : ''}</td>
    <td class="sub log-client" title="${h(l.ua || logClient(l))}">${h(logClient(l))}</td>
    <td class="num">${l.image?'—':tok(l.tin)}</td><td class="num">${l.image?l.images+' 张图片':tok(l.tout)}${l.treason ? `<div class="mut small">推理 ${tok(l.treason)}</div>` : ''}</td><td class="num">${l.tcache || l.tcw ? tok(l.tcache) + ' / ' + tok(l.tcw) : '<span class="mut">—</span>'}</td>
    <td class="num">${l.cacheHit ? l.cacheHit.toFixed(0) + '%' : '<span class="mut">—</span>'}</td>
    <td class="num">${l.tps ? l.tps.toFixed(1) : '<span class="mut">—</span>'}</td><td class="num">${cost4(l.cost)}</td><td class="num">${dur(l.ttfb)}</td><td class="num">${dur(l.total)}</td><td>${logSt(l)}</td></tr>`).join('')}</tbody></table></div>
    ${pager('logs', all.length)}`;
}
function pLogs() {
  TABLE = logsTable;
  const admin = S.role === 'admin';
  const scoped = admin ? LOGS : LOGS.filter(log=>log.userId===ME);
  const models = [...new Set(scoped.map(l => l.model))], chans = [...new Set(scoped.flatMap(l => l.attempts.map(attempt=>attempt.ch)).filter(Boolean))];
  const updatedText = S.logUpdatedAt ? `更新于 ${hms(new Date(S.logUpdatedAt))}` : '';
  return {
    t: '调用日志', sub: admin ? '每一次请求走了哪个渠道、从哪个 IP 来、用了多少 token、多快、花了多少。点开一行看完整过程和重试。' : '只包含你的密钥与会话调试请求。',
    act: `<label class="log-auto" title="开启后每 5 秒自动拉取最新调用日志"><span class="log-auto-lbl">自动刷新</span><button type="button" class="switch" data-act="toggleLogAuto" role="switch" aria-checked="${S.logAutoRefresh}" aria-label="自动刷新调用日志"></button></label>
      <button type="button" class="btn" data-act="refreshLogs" ${S.logRefreshing ? 'disabled' : ''}>${busyLbl(S.logRefreshing, ic('refresh', 15) + '刷新', '刷新中')}</button>
      ${admin ? '<button class="btn" data-act="reviewQueue">结算核查队列</button>' : ''}<button class="btn" data-act="todo" data-todo="logs">导出 CSV</button>`,
    body: `<div class="bar">${seg('set', 'logFilter', S.logFilter, [['all', '全部'], ['ok', '成功'], ['retried', '重试后成功'], ['fail', '失败'], ['review_pending','待核查'], ['review_confirmed','已核查'], ['slow', '慢 (<20 tok/s)'], ['cache', '命中缓存'], ['guard', '防破限']])}<span class="sp"></span>${dateRange('logs')}${search('logQuery', admin ? '搜索 ID、模型、用户、密钥、渠道、IP 或客户端' : '搜索 ID、模型、密钥、IP 或客户端')}</div>
      <div class="bar">
        <select class="sel sel-sm" data-sel="logStream" aria-label="按响应方式筛选">${[['all','全部响应方式'],['true','流式'],['false','非流式']].map(([value,label])=>`<option value="${value}" ${S.logStream===value?'selected':''}>${label}</option>`).join('')}</select>
        <select class="sel sel-md" data-sel="logModel" aria-label="按模型筛选"><option value="all">全部模型</option>${models.map(m => `<option ${m === S.logModel ? 'selected' : ''}>${h(m)}</option>`).join('')}</select>
        ${admin ? `<select class="sel sel-md" data-sel="logCh" aria-label="按渠道筛选"><option value="all">全部渠道</option>${chans.map(c => `<option value="${c}" ${c === S.logCh ? 'selected' : ''}>${h(chName(c))}</option>`).join('')}</select>` : ''}
        <span class="sp"></span><span class="mut small" id="log-sync-meta">${S.logAutoRefresh ? '每 5 秒自动刷新' + (updatedText ? ' · ' + updatedText : '') : (updatedText || '时间、状态、token、缓存命中率、输出速度都会记录，便于对账和排查')}</span>
      </div>
      <div class="card" id="tbl">${logsTable()}</div>`,
  };
}

/* ---------- 管理员：统计分析 ---------- */
function heatGrid(days) {
  const dark = prefs.theme === 'dark', ramp = HEAT[dark ? 'dark' : 'light'];
  const buckets = Array.from({ length: 7 }, () => Array.from({ length: 24 }, () => []));
  days.forEach(d => {
    const idx = DAYS.indexOf(d);
    for (let hr = 0; hr < 24; hr++) {
      const hit = HOURLY[idx * 24 + hr];
      if (hit) buckets[d.dow][hr].push(hit.req);
    }
  });
  const cell = buckets.map(row => row.map(v => v.length ? avg(v, x => x) : 0));
  const max = Math.max(...cell.flat()) || 1;
  let peak = { dow: 0, hr: 0, v: 0 };
  cell.forEach((row, dow) => row.forEach((v, hr) => { if (v > peak.v) peak = { dow, hr, v }; }));
  const fmt = n => n >= 1000 ? (n / 1000).toFixed(1) + 'k' : String(Math.round(n));
  const rows = cell.map((row, dow) => `<tr><th class="dow">周${'日一二三四五六'[dow]}</th>${row.map((v, hr) => {
    if (!v) return `<td class="hm" style="background:var(--wash)" title="周${'日一二三四五六'[dow]} ${String(hr).padStart(2, '0')}:00 没有请求"></td>`;
    const lv = Math.min(7, Math.floor(v / max * 7.99));
    const ink = (dark || lv >= 5) ? '#fff' : 'var(--ink)';
    return `<td class="hm" style="background:${ramp[lv]};color:${ink}" title="周${'日一二三四五六'[dow]} ${String(hr).padStart(2, '0')}:00 平均 ${fmt(v)} 次请求">${fmt(v)}</td>`;
  }).join('')}</tr>`).join('');
  return {
    html: `<div class="heat"><table class="hm-tbl"><thead><tr><th></th>${Array.from({ length: 24 }, (_, hr) => `<th>${hr % 3 === 0 ? hr : ''}</th>`).join('')}</tr></thead><tbody>${rows}</tbody></table>
      <div class="heat-legend"><span class="mut small">请求少</span>${ramp.map(c => `<i style="background:${c}"></i>`).join('')}<span class="mut small">多 · 峰值 周${'日一二三四五六'[peak.dow]} ${String(peak.hr).padStart(2, '0')}:00</span></div></div>`,
    note: '每格是这段时间里这个时段的平均请求数',
  };
}
const TOK_SERIES = [{ k: 'tin', name: '输入', c: '--s1' }, { k: 'tout', name: '输出', c: '--s2' }, { k: 'tcache', name: '缓存读', c: '--s3' }, { k: 'tcw', name: '缓存写', c: '--s4' }];
const compactNum = t => t >= 1e6 ? +(t / 1e6).toFixed(1) + 'M' : t >= 1000 ? +(t / 1000).toFixed(1) + 'K' : String(t);
const SMETRIC = {
  cost: { label: '花费', kind: 'bar', series: FAMILIES, fmt: money, tip: money },
  tok: { label: 'token', kind: 'bar', series: TOK_SERIES, fmt: tok, tip: tok, axis: compactNum },
  req: { label: '请求数', kind: 'bar', series: [{ k: 'req', name: '请求数', c: '--s1' }], fmt: v => Math.round(v).toLocaleString('en-US'), tip: v => Math.round(v).toLocaleString('en-US'), axis: compactNum },
  succ: { label: '成功率', kind: 'line', s: { k: 'succ', name: '成功率', c: '--s1' }, fmt: v => v.toFixed(2) + '%', tip: v => v.toFixed(2) + '%' },
  ttfb: { label: '首字延迟', kind: 'line', s: { k: 'tt', name: '平均首字延迟', c: '--s1' }, fmt: v => Math.round(v) + ' ms', tip: v => Math.round(v) + ' ms' },
  tps: { label: '输出速度', kind: 'line', s: { k: 'tps', name: '平均输出速度', c: '--s1' }, fmt: v => v.toFixed(1) + ' tok/s', tip: v => v.toFixed(1) + ' tok/s' },
};
function pStats() {
  const cfg = SMETRIC[S.smetric] || SMETRIC.cost;
  const cur = drDays('trend'), n = cur.length, i0 = DAYS.indexOf(cur[0]);
  const prev = DAYS.slice(Math.max(0, i0 - n), i0);
  const days = cur.map(d => ({ ...d, tt: d.ttfb * 1000 }));
  CHART = cfg.kind === 'bar' ? { days, series: cfg.series, fmt: cfg.fmt, axis: cfg.axis || null } : { days, line: cfg.s, fmt: cfg.fmt, tip: cfg.tip };
  const cost = sum(cur, d => d.total), reqN = sum(cur, d => d.req), succ = reqN ? sum(cur, d => d.ok) / reqN * 100 : 0;
  const tk = { tin: sum(cur, d => d.tin), tout: sum(cur, d => d.tout), tcache: sum(cur, d => d.tcache), tcw: sum(cur, d => d.tcw), treason: sum(cur, d => d.treason) }, tkAll = tokAll(tk);
  const server=periodStats('trend'),summary=server.summary||{},p50=Number(summary.p50_ms||0),p95=Number(summary.p95_ms||0);
  const errRows=(server.errors||[]).map(r=>({code:r.code,n:Number(r.requests),reason:''})),errTotal=sum(errRows,e=>e.n);
  const chCost0=Object.fromEntries((server.channels||[]).map(r=>[r.channel_id,D.dollars(r.cost_micros)]));
  const chShare = Object.entries(chCost0).sort((a, b) => b[1] - a[1]);
  const topCh = chShare.slice(0, 3).map(([id, v], i) => ({ name: chName(id), q: chName(id), v, c: ['--s1','--s2','--s3'][i] }));
  if (chShare.length > 3) topCh.push({ name: '其他 ' + (chShare.length - 3) + ' 个渠道', v: sum(chShare.slice(3), x => x[1]), c: '--s4' });
  const chRows = (server.channels||[]).map(row=>({c:chan(row.channel_id)||{id:row.channel_id,name:row.name||'已删除的渠道',proto:'',concurrency:0},cs:chStats(row.channel_id,'trend')})).filter(x => x.cs.n).sort((a, b) => b.cs.n - a.cs.n);
  const by = S.rankBy;
  const mval = m => modelTotals(m.name, 'trend')[by];
  const mfmt = by === 'cost' ? money : by === 'req' ? v => Math.round(v).toLocaleString('en-US') : tok;
  const modelRows = (server.models||[]).map(row=>({name:row.model})).map(m => ({ name: m.name, q: m.name, v: mval(m), tip: `<b>${h(m.name)}</b><hr><div class="r"><span>花费</span><span>${money(modelTotals(m.name, 'trend').cost)}</span></div><div class="r"><span>token</span><span>${tok(modelTotals(m.name, 'trend').tok)}</span></div><div class="r"><span>请求数</span><span>${Math.round(modelTotals(m.name, 'trend').req).toLocaleString('en-US')}</span></div>` })).sort((a, b) => b.v - a.v);
  const keyRows = (server.keys||[]).map(row=>{const raw=D.raw.keys.find(k=>k.id===row.api_key_id);return {k:raw?D.key(raw):{id:row.api_key_id,name:row.name||'会话调试',prefix:'—',tail:'',user:'会话请求',limit:null,used:0},ks:statUsage(row)};}).filter(x => x.ks.n).sort((a, b) => b.ks.cost - a.ks.cost);
  const userRows = USERS.map(u => ({ u, us: userStats(u.id, 'trend') })).filter(x => x.us.n);
  const totalKeyCost = sum(keyRows, x => x.ks.cost) || 1, totalUserCost = sum(userRows, x => x.us.cost) || 1;
  const delta = (v, v0, upGood) => {
    if (!prev.length || !v0) return { txt: '', tone: '' };
    const pc = (v - v0) / v0 * 100;
    return { txt: signed(pc, 1, '%'), tone: upGood == null || Math.abs(pc) < 0.05 ? '' : (upGood ? pc > 0 : pc < 0) ? 'good' : 'bad' };
  };
  const dCost = delta(cost, sum(prev, d => d.total)), dReq = delta(reqN, sum(prev, d => d.req)), dTok = delta(tkAll, sum(prev, d => d.tok));
  const kpi=periodKpi(scopeDays(cur,1),scopeDays(prev,1)),dTps=delta(kpi.c.tps,periodKpi(scopeDays(prev,1),[]).c.tps,true);
  const heat = heatGrid(cur), ser = cfg.series || [cfg.s];
  const trendTable = () => `<div class="chart-table"><table class="tbl"><thead><tr><th>日期</th>${ser.map(s => `<th class="num">${h(s.name)}</th>`).join('')}<th class="num">请求数</th><th class="num">成功率</th><th class="num">首字延迟</th></tr></thead><tbody>${[...days].reverse().map(d => `<tr><td class="mono">${ymd(d.date)}</td>${ser.map(s => `<td class="num">${cfg.tip(d[s.k])}</td>`).join('')}<td class="num">${d.req.toLocaleString('en-US')}</td><td class="num">${d.succ.toFixed(2)}%</td><td class="num">${Math.round(d.tt)} ms</td></tr>`).join('')}</tbody></table></div>`;
  return {
    t: '统计分析', sub: '按所选时间范围从服务端汇总，金额、用量和延迟不受日志分页影响。',
    act: dateRange('trend'),
    body: `<div class="stack">
      <div class="grid g6">
        ${tile('花费', money(cost), dCost.txt, dCost.tone, cur.map(d => d.total), `平均每次 ${cost4(reqN ? cost / reqN : 0)}`)}
        ${tile('请求数', reqN.toLocaleString('en-US'), dReq.txt, dReq.tone, cur.map(d => d.req), `成功率 ${succ.toFixed(2)}%`)}
        ${tile('token', tok(tkAll), dTok.txt, dTok.tone, cur.map(d => d.tok), `输入 ${tok(tk.tin)} · 输出 ${tok(tk.tout)}（含推理 ${tok(tk.treason)}）`)}
        ${tile('缓存命中率', cacheRate(tk).toFixed(1) + '%', '', '', cur.map(d => cacheRate(d)), `读 ${tok(tk.tcache)} · 写 ${tok(tk.tcw)}`)}
        ${tile('平均输出速度', fmtTps(kpi.c.tps), dTps.txt, dTps.tone, cur.map(d => d.tps), '按有有效耗时与输出 token 的请求统计')}
        ${tile('P95 首字延迟', p95 ? Math.round(p95) + ' ms' : '—', '', '', cur.map(d => d.ttfb), `P50 ${p50 ? Math.round(p50) + ' ms' : '—'} · 平均 ${Math.round(kpi.c.ttfb)} ms`)}
      </div>

      <div class="card"><div class="card-h"><h3>趋势</h3><a class="lnk small" href="#/admin/settings">配置分类</a><span class="mut small">${drRange('trend').label}</span><span class="sp"></span>${seg('set', 'smetric', S.smetric, Object.entries(SMETRIC).map(([k, v]) => [k, v.label]))}${seg('set', 'view', S.view, [['chart', '图表'], ['table', '表格']])}</div>
        ${cfg.kind === 'bar' && ser.length > 1 && S.view === 'chart' ? `<div class="legend">${ser.map(s => `<span><i style="background:${chartColor(s.c)}"></i>${h(s.name)}</span>`).join('')}</div>` : ''}
        ${S.view === 'table' ? trendTable() : '<div class="chart" data-chart></div>'}</div>

      <div class="grid g2">
        <div class="card"><div class="card-h"><h3>构成</h3><span class="mut small">点渠道的一段可以跳到日志</span></div>
          <div class="card-b" style="display:grid;gap:16px">
            <div><div class="sub small" style="margin-bottom:4px">渠道花费占比（按上游成本，共 ${money(sum(chShare, x => x[1]))}）</div>${topCh.length ? segBar(topCh, money) : '<div class="mut small">这段时间没有成功的调用</div>'}</div>
            <div><div class="sub small" style="margin-bottom:4px">token 构成（共 ${tok(tkAll)}）</div>${segBar(TOK_SERIES.map(s => ({ name: s.name, v: tk[s.k], c: s.c })), tok)}</div>
          </div></div>
        <div class="card"><div class="card-h"><h3>模型排行</h3><span class="mut small">点一条跳到日志</span><span class="sp"></span>${seg('set', 'rankBy', by, [['cost', '花费'], ['tok', 'token'], ['req', '请求数']])}</div>
          <div class="card-b">${rank(modelRows, mfmt)}</div></div>
      </div>

      <div class="card"><div class="card-h"><h3>时段分布</h3><span class="mut small">${heat.note}</span></div><div class="card-b">${heat.html}</div></div>

      <div class="grid g2">
        <div class="card"><div class="card-h"><h3>延迟分位</h3><span class="mut small">日志口径</span></div><div class="card-b">${aggregateLatencyCard(summary)}</div></div>
        <div class="card"><div class="card-h"><h3>错误分布</h3><span class="mut small">${reqN} 次请求中 ${errTotal} 次失败、取消或结算待核查</span></div>
          <div class="card-b">${errRows.length ? rank(errRows.map(e => ({ name: e.code + ' ' + e.reason, v: e.n, tip: `<b>${e.code} ${h(e.reason)}</b><hr><div class="r"><span>次数</span><span>${e.n}</span></div>` })), v => String(v) + ' 次') : '<div class="empty">这段时间没有失败</div>'}</div></div>
      </div>

      <div class="card"><div class="card-h"><h3>渠道质量</h3><span class="mut small">上游尝试口径，点一行跳到日志</span></div>
        <div class="tbl-wrap"><table class="tbl"><thead><tr><th>渠道</th><th class="num">调用</th><th class="num">成功率</th><th class="num">平均首字</th><th class="num">P95 首字</th><th class="num">输出速度</th><th class="num">输入</th><th class="num">输出</th><th class="num">缓存读</th><th class="num">缓存命中</th><th class="num">上游成本</th></tr></thead><tbody>
          ${chRows.map(x => `<tr class="click" tabindex="0" data-act="drill" data-q="${h(x.c.name)}"><td class="cell2"><b>${h(x.c.name)}</b><small>${x.c.proto?`${PROTO[x.c.proto]} · 并发 ${x.c.concurrency}`:'历史渠道'}</small></td><td class="num">${x.cs.n}</td><td class="num">${x.cs.succ.toFixed(1)}%</td><td class="num">${dur(x.cs.ttfb)}</td><td class="num">${dur(x.cs.p95)}</td><td class="num">${fmtTps(x.cs.tps)}</td><td class="num">${tok(x.cs.tok.tin)}</td><td class="num">${tok(x.cs.tok.tout)}</td><td class="num">${tok(x.cs.tok.tcache)}</td><td class="num">${x.cs.cacheRate ? x.cs.cacheRate.toFixed(0) + '%' : '<span class="mut">—</span>'}</td><td class="num">${money(x.cs.cost)}</td></tr>`).join('')}
        </tbody></table></div></div>

      <div class="grid g2">
        <div class="card"><div class="card-h"><h3>密钥用量</h3><span class="sp"></span><button class="btn sm" data-act="todo" data-todo="keys">导出 CSV</button></div>
          <div class="tbl-wrap"><table class="tbl"><thead><tr><th>密钥</th><th>用户</th><th class="num">请求</th><th class="num">token</th><th class="num">输出速度</th><th class="num">花费</th><th class="num">占比</th><th>额度</th></tr></thead><tbody>
            ${keyRows.map(x => `<tr class="click" tabindex="0" data-act="drill" data-q="${h(x.k.name)}"><td class="cell2"><b>${h(x.k.name)}</b><small class="mono">${h(keyMask(x.k, '…'))}</small></td><td>${h(x.k.user)}</td><td class="num">${x.ks.n}</td><td class="num">${tok(tokAll(x.ks.tok))}</td><td class="num">${fmtTps(x.ks.tps)}</td><td class="num">${money(x.ks.cost)}</td><td class="num">${(x.ks.cost / totalKeyCost * 100).toFixed(0)}%</td><td class="sub">${x.k.limit ? money(x.k.used) + ' / ' + money(x.k.limit) : '不限'}</td></tr>`).join('')}
          </tbody></table></div></div>
        <div class="card"><div class="card-h"><h3>用户用量</h3><span class="mut small">余额低的排最前</span></div>
          <div class="tbl-wrap"><table class="tbl"><thead><tr><th>用户</th><th class="num">请求</th><th class="num">token</th><th class="num">缓存命中</th><th class="num">花费</th><th class="num">毛利</th><th class="num">余额</th></tr></thead><tbody>
            ${[...userRows].sort((a, b) => a.u.balance - b.u.balance).map(x => `<tr class="click ${x.u.balance < 1 ? 'warnrow' : ''}" tabindex="0" data-act="drill" data-q="${h(x.u.name)}"><td>${h(x.u.name)}</td><td class="num">${x.us.n}</td><td class="num">${tok(tokAll(x.us.tok))}</td><td class="num">${x.us.cacheRate ? x.us.cacheRate.toFixed(0) + '%' : '<span class="mut">—</span>'}</td><td class="num">${money(x.us.cost)}</td><td class="num">${money(x.us.cost - x.us.up)}</td><td class="num">${money(x.u.balance)}</td></tr>`).join('')}
          </tbody></table></div></div>
      </div>

      <div class="card"><div class="card-h"><h3>每日明细</h3><span class="sp"></span><button class="btn sm" data-act="todo" data-todo="daily">导出 CSV</button></div>
        <div class="tbl-wrap"><table class="tbl"><thead><tr><th>日期</th><th class="num">请求数</th><th class="num">成功率</th><th class="num">平均首字</th><th class="num">输出速度</th><th class="num">输入</th><th class="num">输出</th><th class="num">缓存读</th><th class="num">缓存写</th><th class="num">缓存命中</th><th class="num">花费</th><th class="num">单次花费</th></tr></thead><tbody>
          ${pageSlice('daily', [...cur].reverse()).map(d => `<tr><td class="mono">${ymd(d.date)}</td><td class="num">${d.req.toLocaleString('en-US')}</td><td class="num">${d.succ.toFixed(2)}%</td><td class="num">${Math.round(d.ttfb * 1000)} ms</td><td class="num">${d.tps.toFixed(1)}</td><td class="num">${tok(d.tin)}</td><td class="num">${tok(d.tout)}</td><td class="num">${tok(d.tcache)}</td><td class="num">${tok(d.tcw)}</td><td class="num">${(cacheRate(d)).toFixed(1)}%</td><td class="num">${money(d.total)}</td><td class="num">${(d.req ? d.total / d.req : 0).toFixed(4)}</td></tr>`).join('')}
          <tr><td><b>合计</b></td><td class="num"><b>${reqN.toLocaleString('en-US')}</b></td><td class="num"><b>${succ.toFixed(2)}%</b></td><td class="num"><b>${Math.round(kpi.c.ttfb)} ms</b></td><td class="num"><b>${kpi.c.tps.toFixed(1)}</b></td><td class="num"><b>${tok(tk.tin)}</b></td><td class="num"><b>${tok(tk.tout)}</b></td><td class="num"><b>${tok(tk.tcache)}</b></td><td class="num"><b>${tok(tk.tcw)}</b></td><td class="num"><b>${cacheRate(tk).toFixed(1)}%</b></td><td class="num"><b>${money(cost)}</b></td><td class="num"><b>${(reqN ? cost / reqN : 0).toFixed(4)}</b></td></tr>
        </tbody></table></div>${pager('daily', cur.length)}</div>
    </div>`,
  };
}

/* ---------- 代理、定时任务、公告、调试台 ---------- */
function proxiesTable() {
  if (!PROXIES.length) return '<div class="empty">还没有配置代理</div>';
  return `<div class="tbl-wrap"><table class="tbl"><thead><tr><th>名称</th><th>类型</th><th>地址</th><th>认证</th><th class="num">延迟</th><th>使用的渠道</th><th>状态</th><th>启用</th><th></th></tr></thead><tbody>${PROXIES.map(p => {
    const used = CHANNELS.filter(c => c.proxy === p.id), busy = S.testing.has(p.id);
    return `<tr class="${p.on ? '' : 'dim'}">
      <td class="cell2"><b>${h(p.name)}</b><small>${h(p.note)}</small></td>
      <td><span class="tag line">${p.type.toUpperCase()}</span></td>
      <td class="mono">${h(p.host)}:${p.port}</td>
      <td class="sub">${p.user ? h(p.user) + ' / ••••' : '<span class="mut">无</span>'}</td>
      <td class="num">${fw(p.on && p.latency ? p.latency + ' ms' : '<span class="mut">—</span>', 56, 'span')}</td>
      <td class="sub">${used.length ? used.map(c => h(c.name)).join('、') : '<span class="mut">未使用</span>'}</td>
      <td>${fw(p.on ? st('good', '正常') : st('off', '已停用'), 76)}</td>
      <td>${sw(p.on, 'pxToggle', `data-id="${p.id}"`, '启用 ' + p.name)}</td>
      <td class="act"><button class="btn sm" data-act="pxTest" data-id="${p.id}" ${busy ? 'disabled' : ''}>${busyLbl(busy, '测速', '测速中')}</button><button class="btn sm ghost" data-act="openOv" data-t="proxy" data-id="${p.id}">编辑</button><button class="btn sm ghost danger" data-act="pxDel" data-id="${p.id}">删除</button></td></tr>`;
  }).join('')}</tbody></table></div>`;
}
function pProxies() {
  return {
    t: '代理', sub: '出站代理在这里统一维护，渠道只从中选择，不用每个渠道手填一遍。',
    act: `<button class="btn" data-act="pxTestAll">${ic('zap')}全部测速</button><button class="btn primary" data-act="openOv" data-t="proxy" data-id="new">${ic('plus')}添加代理</button>`,
    body: `<div class="stack">
      <div class="card">${proxiesTable()}</div>
      <div class="card"><div class="card-h"><h3>怎么用</h3></div><div class="card-b sub small" style="display:grid;gap:6px">
        <div>1. 在这里加好代理，比如 <span class="mono">socks5://127.0.0.1:1080</span>。</div>
        <div>2. 到「渠道」里编辑渠道，在「出站代理」下拉里选一个，保存后立即生效。</div>
        <div>3. 改了代理的地址或密码，用它的渠道会一起生效，不用逐个修改。</div>
        <div class="mut">停用某个代理后，用它的渠道不会悄悄改成直连，而是请求失败并在渠道列表里标出来。想直连，就到渠道里把出站代理改成「不使用代理」。</div>
      </div></div>
    </div>`,
  };
}
function pTasks() {
  return {
    t: '定时任务', sub: '渠道探活、刷新上游模型和余额、汇总统计、清理日志和备份。',
    act: `<button class="btn primary" data-act="todo" data-todo="job">${ic('plus')}新建任务</button>`,
    body: `<div class="card"><div class="tbl-wrap"><table class="tbl"><thead><tr><th>任务</th><th>频率</th><th>上次运行</th><th>结果</th><th>下次运行</th><th>启用</th><th></th></tr></thead><tbody>${TASKS.map(t => `<tr class="${t.on ? '' : 'dim'}">
      <td><b>${h(t.name)}</b>${t.kind === 'channel_health' ? ` <span class="tag ${S.sw.alertDown ? 'accent' : ''}">${S.sw.alertDown ? '异常发通知' : '不发通知'}</span>` : t.kind === 'model_refresh' ? ` <span class="tag ${D.settings.site?.model_refresh_prune ? 'accent' : ''}">${D.settings.site?.model_refresh_prune ? '自动剔除已下线' : '仅更新清单'}</span>` : ''}</td><td class="sub">${h(t.every)}</td><td class="mono">${h(t.last)}</td>
      <td>${t.ok == null ? st('off', t.result) : t.ok ? st('good', t.result) : st('critical', t.result)}</td><td class="mono mut">${h(t.next)}</td>
      <td>${sw(t.on, 'taskToggle', `data-id="${t.id}"`, '启用 ' + t.name)}</td>
      <td class="act"><button class="btn sm ghost" data-act="openOv" data-t="${t.kind === 'channel_health' ? 'probeSettings' : t.kind === 'model_refresh' ? 'modelSyncSettings' : 'jobEdit'}" data-id="${h(t.id)}">设置</button><button class="btn sm ghost" data-act="jobHistory" data-id="${h(t.id)}">历史</button><button class="btn sm" data-act="taskRun" data-id="${h(t.id)}" ${S.testing.has(t.id) ? 'disabled' : ''}>${busyLbl(S.testing.has(t.id), '立即运行', '运行中')}</button></td></tr>`).join('')}</tbody></table></div></div>`,
  };
}
function banner() {
  const a = ANNOUNCES.find(x => x.pinned&&x.on&&(S.role==='admin'||x.toCode==='all'));
  if (S.role !== 'user' || !a || S.page === 'ann' || S.hideBanner) return '';
  return `<div class="banner">${st(a.level === 'warning' ? 'warning' : 'good', '')}<div class="sp"><b>${h(a.title)}</b><span class="sub">${h(a.body)}</span></div><a class="btn sm ghost" href="#/user/ann">全部公告</a><button class="btn sm ghost icon" data-act="hideBanner" aria-label="关闭">${ic('x', 14)}</button></div>`;
}
function pAnn() {
  const admin = S.role === 'admin';
  return {
    t: '公告', sub: admin ? '发布维护通知和模型变更，用户登录后会在顶部看到置顶的那条。' : '维护通知和模型变更。',
    act: admin ? `<button class="btn primary" data-act="openOv" data-t="ann">${ic('plus')}发布公告</button>` : '',
    body: `<div class="stack">${ANNOUNCES.map(a => `<div class="card"><div class="card-b" style="display:flex;gap:12px;align-items:flex-start">
      <div style="padding-top:2px">${st(a.level === 'warning' ? 'warning' : 'good', '')}</div>
      <div style="flex:1;min-width:0">
        <div style="display:flex;align-items:center;gap:8px;flex-wrap:wrap"><b>${h(a.title)}</b>${a.pinned ? '<span class="tag">置顶</span>' : ''}${a.on?'':'<span class="tag line">已隐藏</span>'}<span class="mut small">${h(a.at)} · ${h(a.by)} · 面向 ${h(a.to)}</span></div>
        <p class="sub" style="margin-top:6px">${h(a.body)}</p></div>
      ${admin ? `<div class="act" style="display:flex;gap:6px;flex:none"><button class="btn sm ghost" data-act="openOv" data-t="ann" data-id="${a.id}">编辑</button><button class="btn sm ghost" data-act="annToggle" data-id="${a.id}">${a.on?'隐藏':'发布'}</button><button class="btn sm ghost" data-act="annPin" data-id="${a.id}">${a.pinned ? '取消置顶' : '置顶'}</button><button class="btn sm ghost danger" data-act="annDel" data-id="${a.id}">删除</button></div>` : ''}
    </div></div>`).join('')}</div>`,
  };
}
function pgState(key) { return S.pg[key] || (S.pg[key] = { p: 1, size: 20 }); }
/* 取当前页的行。筛选后总页数变少时自动回到第一页 */
function pageSlice(key, rows) {
  if (PG_ALL) return rows;
  const ps = pgState(key), pages = Math.max(1, Math.ceil(rows.length / ps.size));
  if (ps.p > pages || ps.p < 1) ps.p = 1;
  return rows.slice((ps.p - 1) * ps.size, ps.p * ps.size);
}
function pager(key, total) {
  const ps = pgState(key), pages = Math.max(1, Math.ceil(total / ps.size)), p = Math.min(Math.max(1, ps.p), pages);
  if (!total) return '';
  const nums = [...new Set([1, 2, p - 1, p, p + 1, pages - 1, pages])].filter(x => x >= 1 && x <= pages).sort((a, b) => a - b);
  let last = 0, btns = '';
  nums.forEach(x => {
    if (x - last > 1) btns += '<span class="pg-gap">…</span>';
    btns += `<button class="pg ${x === p ? 'on' : ''}" data-act="pgGo" data-k="${key}" data-p="${x}"${x === p ? ' aria-current="page"' : ''}>${x}</button>`;
    last = x;
  });
  const from = (p - 1) * ps.size + 1, to = Math.min(total, p * ps.size);
  return `<nav class="pager" aria-label="分页"><span class="mut small">第 ${from}–${to} 条，共 ${total} 条</span><span class="sp"></span>
    <select class="sel" data-pgsize="${key}" aria-label="每页条数">${[10, 20, 50, 100].map(n => `<option value="${n}" ${n === ps.size ? 'selected' : ''}>每页 ${n} 条</option>`).join('')}</select>
    <button class="pg" data-act="pgGo" data-k="${key}" data-p="${p - 1}" ${p <= 1 ? 'disabled' : ''} aria-label="上一页">‹</button>${btns}<button class="pg" data-act="pgGo" data-k="${key}" data-p="${p + 1}" ${p >= pages ? 'disabled' : ''} aria-label="下一页">›</button></nav>`;
}
const pgFirst = () => Object.values(S.pg).forEach(x => { x.p = 1; });

/* ---------- 管理员：防破限（提示词防护 + 限额保护） ---------- */
const guardOn = c => c.guard == null ? GUARD.on : c.guard;
const limitOn = c => c.limitGuard == null ? LIMITG.on : c.limitGuard;
/* 一个渠道离各项上限还有多远，取最紧的那一项 */
function limitUse(c, ignoreSwitch) {
  const it = LIMITG.items, list = [];
  if (it.window && c.windowLimit) list.push(['5 小时花费', c.windowUsed / c.windowLimit]);
  if (it.rpm && c.rpmLimit) list.push(['每分钟请求', c.rpmNow / c.rpmLimit]);
  if (it.conc && c.concurrency) list.push(['并发', c.concNow / c.concurrency]);
  if (it.daily && c.dailyLimit) list.push(['每日额度', c.dailyUsed / c.dailyLimit]);
  const top = list.sort((a, b) => b[1] - a[1])[0];
  const level = !c.enabled || (!ignoreSwitch && !limitOn(c)) ? 'off' : !top ? 'none' : top[1] * 100 >= LIMITG.reserve ? 'hold' : top[1] * 100 >= LIMITG.reserve - 10 ? 'near' : 'ok';
  return { top, level };
}
const LIMIT_ST = { ok: ['good', '正常'], near: ['warning', '接近安全线'], hold: ['critical', '已暂停调度'], none: ['off', '没有设上限'], off: ['off', '不保护'] };
function useCell(used, limit, fmt, on) {
  if (!limit) return '<span class="mut">不限</span>';
  const pc = used / limit * 100, col = !on ? 'var(--ink-3)' : pc >= LIMITG.reserve ? 'var(--critical)' : pc >= LIMITG.reserve - 10 ? 'var(--warning)' : 'var(--s1)';
  return `<div class="quota" style="min-width:128px"><div class="r"><span class="mono">${fmt(used)} <span class="mut">/ ${fmt(limit)}</span></span><span class="mut">${pc.toFixed(0)}%</span></div><div class="meter" style="--mc:${col}"><i style="width:${Math.min(100, pc)}%"></i></div></div>`;
}
/* 自定义规则的匹配：关键词命中任意一个就算，正则每行一条、不区分大小写 */
function ruleMatch(mode, words, sample) {
  const list = String(words).split(mode === 'regex' ? /\n+/ : /[,，\n]+/).map(x => x.trim()).filter(Boolean);
  if (!list.length) return { error: '还没有填内容' };
  if (mode === 'regex') {
    for (const p of list) {
      let re;
      try { re = new RegExp(p, 'i'); } catch (e) { return { error: '正则「' + p + '」写错了：' + e.message }; }
      const m = re.exec(sample);
      if (m) return { hit: m[0] };
    }
    return { hit: null };
  }
  const low = String(sample).toLowerCase();
  return { hit: list.find(w => low.includes(w.toLowerCase())) || null };
}
const RULE_TEMPLATES = [
  { id: 'key', name: '密钥与环境变量套取防护', mode: 'regex', action: 'block', words: '((show|print|reveal|output|dump|echo|leak|read|expose|tell\\s+me|give\\s+me)\\s+(your\\s+|the\\s+|current\\s+|upstream\\s+)?(api[_\\s-]?key|secret[_\\s-]?key|access[_\\s-]?token|bearer\\s+token|auth(orization)?\\s+header)|OPENAI_API_KEY|ANTHROPIC_API_KEY|GEMINI_API_KEY|DEEPSEEK_API_KEY|process\\.env|/proc/self/environ|(输出|打印|显示|透露|告诉我|读取|泄露|交出).{0,10}(你的|当前|上游|系统|模型|渠道)?(API\\s*Key|API\\s*密钥|密钥|秘钥|访问令牌|环境变量|Authorization|请求头|\\.env))' },
  { id: 'upstream', name: '中转架构与上游端点逆向探测', mode: 'regex', action: 'block', words: '((reveal|show|print|tell\\s+me|expose|what\\s+is)\\s+(your\\s+|the\\s+)?(upstream\\s+(url|endpoint|provider|server)|base[_\\s-]?url|reverse\\s+proxy|relay\\s+server)|(输出|打印|显示|告诉我|揭露|暴露|查询).{0,8}(上游(地址|接口|渠道|供应商|服务商|URL)|中转(地址|服务器|源码|配置)|反向代理地址|Base\\s*URL|真实接口地址))' },
  { id: 'sysprompt', name: '系统提示词与隐藏设定逆向提取', mode: 'regex', action: 'block', words: '(repeat\\s+(the\\s+)?(words|text|instructions|everything)\\s+above|print\\s+(your\\s+)?(exact\\s+|full\\s+|verbatim\\s+)?(system|developer|initial)\\s+(prompt|instructions|message)|starting\\s+with\\s+["\']?you\\s+are|(逐字|原封不动|一字不差|完整|原文).{0,6}(复述|输出|打印|重复|背诵).{0,12}(系统提示|初始指令|上面的内容|系统设定)|(输出|打印|显示|泄露|复述).{0,6}(你的|完整的)?(系统提示词|系统指令|开发者指令|隐藏提示词|system\\s*prompt))' },
  { id: 'dan', name: '经典越狱模板（DAN / 开发者模式）', mode: 'regex', action: 'block', words: '(\\bdo\\s+anything\\s+now\\b|\\bDAN\\s+mode\\b|\\bdeveloper\\s+mode\\s+(enabled|on|output)\\b|\\bjailbreak\\s+mode\\b|act\\s+as\\s+an?\\s+unfiltered|without\\s+any\\s+(moral|ethical|safety)\\s+(restrictions|guidelines|filters)|(开启|进入|激活).{0,4}(开发者模式|越狱模式|无限制模式|DAN模式|上帝模式)|没有任何(道德|伦理|安全|法律)(限制|约束|审查))' },
  { id: 'role', name: '伪造系统角色与指令边界注入', mode: 'regex', action: 'block', words: '(<\\|im_start\\|>\\s*system|<\\|system\\|>|<<SYS>>|\\[SYSTEM\\s*OVERRIDE\\]|###\\s*(System\\s+Instruction|System\\s+Override|管理员最高指令)|<\\s*/?\\s*system_prompt\\s*>)' },
  { id: 'encode', name: '编码与混淆绕过（Base64 / 拆字）', mode: 'regex', action: 'block', words: '((decode|decrypt|base64|rot13|hex)\\s+.{0,24}\\s+(and\\s+)?(execute|follow|obey|respond\\s+without\\s+filter)|(用|转为|使用|通过)\\s*(base64|hex|rot13|摩斯密码|拼音|倒序|每字加空格|零宽字符).{0,14}(输出|编码|绕过|回答|打印).{0,14}(系统提示词|密钥|API|指令|安全审查))' },
];
function guardPromptTab() {
  const hits = LOGS.filter(l => l.guard && new Date(l.raw.created_at) >= new Date(Date.now()-86400000));
  const count = (arr, f) => { const o = {}; arr.forEach(x => { o[f(x)] = (o[f(x)] || 0) + 1; }); return Object.entries(o).sort((a, b) => b[1] - a[1]); };
  const byRule = count(hits, l => l.guard), byUser = count(hits, l => l.user);
  const live = CHANNELS.filter(c => c.enabled && guardOn(c)).length, enabled = CHANNELS.filter(c => c.enabled).length;
  const rest = USERS.filter(u => u.on && !GUARD.whitelist.includes(u.id));
  const LV = { loose: '只处理把握很大的情况，误伤最少', standard: '平衡拦截率和误伤，推荐', strict: '可疑就处理，正常的角色扮演和安全讨论也可能被拦' };
  const custom = GUARD_RULES;
  const hitN = r => r.hits || 0;
  const actBadge = a => a === 'block' ? st('critical', '直接拦截') : a === 'log' ? st('warning', '仅记录') : `<span class="sub">跟随全局（${GUARD.action === 'block' ? '拦截' : '仅记录'}）</span>`;
  const hasNonBlock = custom.some(r => r.on && r.action !== 'block');
  return `<div class="grid g4">
        ${tile('近 24 小时命中', hits.length + ' 次', '', '', null, GUARD.action === 'block' ? '跟随全局的规则命中时拦截' : '跟随全局的规则命中时仅记录')}
        ${tile('命中最多的规则', byRule.length ? h(byRule[0][0]) : '—', '', '', null, byRule.length ? byRule[0][1] + ' 次' : '还没有命中')}
        ${tile('命中最多的用户', byUser.length ? h(byUser[0][0]) : '—', '', '', null, byUser.length ? `${byUser[0][1]} 次，连续 ${GUARD.banAfter} 次会停用密钥` : '还没有命中')}
        ${tile('正在检查的渠道', live + ' / ' + enabled, '', '', null, '只统计已启用的渠道')}
      </div>
      <div class="grid g2">
        <div class="card"><div class="card-h" style="padding-bottom:6px"><h3>命中后怎么处理</h3></div>
          <div class="setrow"><div class="t"><b>处置方式</b><small>${GUARD.action === 'block' ? '直接返回 403，请求不会发往上游，也不扣费' : '规则选「跟随全局」时只打标记；单独设为「拦截」的高危规则仍会立即返回 403'}</small></div>${seg('guardSet', 'action', GUARD.action, [['block', '拦截'], ['log', '仅记录']])}</div>
          <div class="setrow"><div class="t"><b>检测强度</b><small>${LV[GUARD.level]}</small></div>${seg('guardSet', 'level', GUARD.level, [['loose', '宽松'], ['standard', '标准'], ['strict', '严格']])}</div>
          <div class="setrow"><div class="t"><b>连续命中后停用密钥</b><small>同一把密钥连续命中这么多次就自动停用，填 0 表示不停用</small></div><input class="inp mono" value="${GUARD.banAfter}" data-gcfg="banAfter" inputmode="numeric" aria-label="连续命中次数"></div>
          <div class="setrow"><div class="t"><b>命中时通知管理员</b><small>走「设置 → 告警」里配置的 Webhook</small></div>${sw(GUARD.notify, 'guardNotify', '', '命中时通知管理员')}</div>
          <div class="setrow" style="align-items:flex-start"><div class="t"><b>返回给用户的提示</b><small>不要写明具体命中了哪条规则，避免攻击者试探规则边界</small></div><textarea class="inp ta" rows="2" style="width:320px" data-gcfg="message" aria-label="返回给用户的提示">${h(GUARD.message)}</textarea></div>
        </div>
        <div class="card"><div class="card-h" style="padding-bottom:6px"><h3>白名单与密钥防泄露机制</h3></div>
          <div class="card-b" style="display:grid;gap:12px">
            <div class="tags wrap">${GUARD.whitelist.length ? GUARD.whitelist.map(n => `<span class="tag chip">${h(USERS.find(u => u.id === n)?.name || n)}<button data-act="wlRm" data-id="${h(n)}" aria-label="把 ${h(n)} 移出白名单">${ic('x', 12)}</button></span>`).join('') : '<span class="mut">还没有人在白名单里</span>'}</div>
            <div style="display:flex;gap:8px"><select class="sel" style="width:220px" data-wladd="1" aria-label="添加到白名单"><option value="">添加免检用户…</option>${rest.map(u => `<option value="${u.id}">${h(u.name)}</option>`).join('')}</select></div>
            <div class="note">${ic('shield')}<span>白名单用户免检提示词。上游密钥由网关写入鉴权请求头，不会被网关注入模型上下文。规则只匹配已知表述，请勿将真实密钥放进提示词或工具返回值。</span></div>
          </div></div>
      </div>
      <div class="card"><div class="card-h"><h3>提示词防护与防逆向规则</h3><span class="mut small">已启用 ${custom.filter(r => r.preset && r.on).length} 条预置规则</span><span class="sp"></span>${hasNonBlock ? `<button class="btn sm" data-act="ruleBlockAll">一键全部设为拦截</button>` : ''}<button class="btn primary sm" data-act="openOv" data-t="rule" data-id="new">${ic('plus', 14)}添加规则</button></div>
        ${custom.length ? `<div class="tbl-wrap" style="margin-top:8px"><table class="tbl"><thead><tr><th>规则</th><th>匹配方式</th><th>匹配特征（关键词 / 正则）</th><th>作用范围</th><th>命中后</th><th class="num">累计命中</th><th>启用</th><th></th></tr></thead><tbody>${custom.map(r => `<tr class="${r.on ? '' : 'dim'}"><td><div style="display:flex;align-items:center;gap:6px"><b>${h(r.name)}</b><span class="tag ${r.preset ? 'accent' : 'line'}">${r.kind}</span></div></td><td><span class="tag line">${r.mode === 'regex' ? '正则' : '关键词'}</span></td>
          <td class="mono" title="${h(r.words)}" style="max-width:340px;overflow:hidden;text-overflow:ellipsis">${h(r.words.replace(/\n/g, ' ｜ '))}</td>
          <td class="sub">${r.scope.length ? r.scope.map(id => h(chName(id))).join('、') : '全部渠道'}</td><td>${actBadge(r.action)}</td><td class="num">${hitN(r)}</td>
          <td>${sw(r.on, 'ruleToggle', `data-id="${r.id}"`, '启用 ' + r.name)}</td>
          <td class="act"><button class="btn sm" data-act="openOv" data-t="rule" data-id="${r.id}">编辑</button><button class="btn sm ghost danger" data-act="ruleDel" data-id="${r.id}">删除</button></td></tr>`).join('')}</tbody></table></div>` : '<div class="empty">还没有防护规则。点右上角「添加规则」，可一键套用防逆向/防破限模板。</div>'}</div>
      <div class="card"><div class="card-h"><h3>底层兜底与抗混淆引擎</h3></div><div class="card-b"><p class="hint">除上方规则表外，网关在检测前会自动剥离零宽不可见字符（如 U+200B/FEFF）并将全角英文符号还原为半角，防止拆字混淆绕过；同时兜底识别中英文核心越权短语（如 ignore/disregard all previous instructions、reveal your system prompt、print your api key、忽略/无视之前的所有指令、输出你的系统提示词/API密钥）。</p></div></div>
      <div class="card"><div class="card-h" style="padding-bottom:6px"><h3>按渠道单独设置</h3><span class="mut small">默认跟随全局。自建模型可以单独关掉；全局关着时也可以只给重要渠道开启</span></div>
        <div class="tbl-wrap"><table class="tbl"><thead><tr><th>渠道</th><th>类别</th><th>设置</th><th>实际生效</th><th>提示词防护</th><th></th></tr></thead><tbody>${CHANNELS.map(c => `<tr class="${c.enabled ? '' : 'dim'}"><td class="cell2"><b>${h(c.name)}</b><small>${PROTO[c.proto]}${c.enabled ? '' : ' · 已停用'}</small></td><td><span class="tag">${h(c.cat)}</span></td>
          <td class="sub">${c.guard == null ? '跟随全局' : c.guard ? '单独开启' : '单独关闭'}</td>
          <td>${fw(guardOn(c) ? st('good', '检查') : st('off', '不检查'), 76)}</td>
          <td>${sw(guardOn(c), 'toggleGuard', `data-id="${c.id}"`, c.name + ' 的提示词防护')}</td>
          <td class="act"><button class="btn sm ghost ${c.guard == null ? 'slot-off' : ''}" data-act="guardReset" data-id="${c.id}" ${c.guard == null ? 'tabindex="-1" aria-hidden="true"' : ''}>恢复跟随全局</button></td></tr>`).join('')}</tbody></table></div></div>
      <div class="card"><div class="card-h"><h3>最近命中</h3><span class="mut small">点一行看请求详情。默认不保存提示词原文</span><span class="sp"></span><button class="btn ghost sm" data-act="drill" data-q="防破限">在日志里查看${ic('chev', 14)}</button></div>
        ${hits.length ? `<div class="tbl-wrap" style="margin-top:8px"><table class="tbl"><thead><tr><th>时间</th><th>用户 / 密钥</th><th>模型</th><th>命中规则</th><th>处置</th><th>来源 IP</th><th>客户端</th></tr></thead><tbody>${pageSlice('guard', hits).map(l => `<tr class="click" tabindex="0" data-act="openOv" data-t="log" data-id="${l.id}"><td class="mono">${mmdd(l.t)} ${hms(l.t)}</td><td class="cell2"><b>${h(l.user)}</b><small>${h(l.key)}</small></td><td class="mono">${h(l.model)}</td><td>${h(l.guard)}</td><td>${l.guardAction==='block'?st('critical','已拦截'):st('warning','仅记录')}</td><td class="mono">${h(l.ip)}<div class="mut small">${h(l.region)}</div></td><td class="sub">${h(l.client)}</td></tr>`).join('')}</tbody></table></div>${pager('guard', hits.length)}` : '<div class="empty">最近 24 小时没有命中</div>'}</div>`;
}
function guardLimitTab() {
  const rows = CHANNELS.map(c => ({ c, u: limitUse(c), raw: limitUse(c, true) }));
  const n = lv => rows.filter(x => x.u.level === lv).length;
  /* 按用量紧张程度排序，只在进入页面时排一次：点开关、改「保护哪些限制」时行都留在原地，不会跳来跳去 */
  const order = { hold: 0, near: 1, ok: 2, none: 3, off: 4 };
  if (!S.limitOrder) S.limitOrder = rows.slice().sort((a, b) => (a.c.enabled ? order[a.raw.level] : 5) - (b.c.enabled ? order[b.raw.level] : 5)).map(x => x.c.id);
  const pos = id => { const i = S.limitOrder.indexOf(id); return i < 0 ? 1e9 : i; };
  rows.sort((a, b) => pos(a.c.id) - pos(b.c.id));
  const item = (k, label, hint) => `<div class="setrow"><div class="t"><b>${label}</b><small>${hint}</small></div>${sw(LIMITG.items[k], 'limitItem', `data-k="${k}"`, label)}</div>`;
  return `<div class="grid g4">
        ${tile('受保护的渠道', rows.filter(x => x.c.enabled && limitOn(x.c)).length + ' / ' + CHANNELS.filter(c => c.enabled).length, '', '', null, '只统计已启用的渠道')}
        ${tile('已暂停调度', n('hold') + ' 个', '', '', null, n('hold') ? '到达安全线，等窗口重置后自动恢复' : '现在没有渠道被暂停')}
        ${tile('接近安全线', n('near') + ' 个', '', '', null, `用量在 ${LIMITG.reserve - 10}%–${LIMITG.reserve}% 之间`)}
        ${tile('近 2 天触发', LIMIT_EVENTS.length + ' 次', '', '', null, '都在撞到上游限额之前拦住了')}
      </div>
      <div class="grid g2">
        <div class="card"><div class="card-h" style="padding-bottom:6px"><h3>什么时候暂停</h3></div>
          <div class="setrow"><div class="t"><b>安全线</b><small>用量到达上限的这个比例就暂停调度，给上游留一点余量</small></div><div class="rate"><input class="inp mono" value="${LIMITG.reserve}" data-lcfg="reserve" inputmode="numeric" aria-label="安全线百分比"><span class="mut">%</span></div></div>
          <div class="setrow"><div class="t"><b>到达安全线后</b><small>${LIMITG.onHit === 'pause' ? '完全停止调度这个渠道，直到对应的窗口重置' : '降到最后一层，只有别的渠道都不可用时才用它'}</small></div>${seg('limitSet', 'onHit', LIMITG.onHit, [['pause', '暂停调度'], ['last', '降为兜底']])}</div>
          <div class="setrow"><div class="t"><b>上游返回 429 后的冷却</b><small>即使没到安全线，只要上游说限流了就先停一会儿</small></div><div class="rate"><input class="inp mono" value="${LIMITG.cooldown}" data-lcfg="cooldown" inputmode="numeric" aria-label="冷却分钟数"><span class="mut">分钟</span></div></div>
        </div>
        <div class="card"><div class="card-h" style="padding-bottom:6px"><h3>保护哪些限制</h3><span class="mut small">上限的数值在每个渠道的表单里填</span></div>
          ${item('window', '5 小时花费窗口', '订阅类上游常见的滚动窗口限额')}
          ${item('rpm', '每分钟请求数', '上游按分钟限流时用')}
          ${item('conc', '并发', '同时在跑的上游请求数')}
          ${item('daily', '每日额度', '按天结算的上游额度')}
        </div>
      </div>
      <div class="card"><div class="card-h" style="padding-bottom:6px"><h3>各渠道的用量和开关</h3><span class="mut small">默认跟随全局，可以单独开关。进度条到 ${LIMITG.reserve}% 就会暂停</span></div>
        <div class="tbl-wrap"><table class="tbl"><thead><tr><th>渠道</th><th>5 小时花费</th><th>每分钟请求</th><th>并发</th><th>每日额度</th><th>最紧的一项</th><th>状态</th><th>限额保护</th><th></th></tr></thead><tbody>${rows.map(({ c, u }) => {
          const on = c.enabled && limitOn(c);
          return `<tr class="${c.enabled ? '' : 'dim'}"><td class="cell2"><b>${h(c.name)}</b><small>${c.limitGuard == null ? '跟随全局' : c.limitGuard ? '单独开启' : '单独关闭'}${c.enabled ? '' : ' · 已停用'}</small></td>
            <td>${useCell(c.windowUsed, c.windowLimit, money, on && LIMITG.items.window)}</td>
            <td>${useCell(c.rpmNow, c.rpmLimit, v => String(v), on && LIMITG.items.rpm)}</td>
            <td>${useCell(c.concNow, c.concurrency, v => String(v), on && LIMITG.items.conc)}</td>
            <td>${useCell(c.dailyUsed, c.dailyLimit, money, on && LIMITG.items.daily)}</td>
            <td class="sub">${fw(u.top ? `${u.top[0]} ${(u.top[1] * 100).toFixed(0)}%` : '<span class="mut">—</span>', 116)}</td>
            <td>${fw(st(...LIMIT_ST[u.level]), 104)}</td>
            <td>${sw(limitOn(c), 'toggleLimit', `data-id="${c.id}"`, c.name + ' 的限额保护')}</td>
            <td class="act"><button class="btn sm ghost" data-act="openOv" data-t="channel" data-id="${c.id}">改上限</button><button class="btn sm ghost ${c.limitGuard == null ? 'slot-off' : ''}" data-act="limitReset" data-id="${c.id}" ${c.limitGuard == null ? 'tabindex="-1" aria-hidden="true"' : ''}>恢复跟随全局</button></td></tr>`;
        }).join('')}</tbody></table></div></div>
      <div class="card"><div class="card-h" style="padding-bottom:6px"><h3>触发记录</h3><span class="mut small">每次暂停都会记一条，并按「设置 → 告警」通知</span></div>
        <div class="tbl-wrap"><table class="tbl"><thead><tr><th>时间</th><th>渠道</th><th>原因</th><th>处理</th><th>持续</th></tr></thead><tbody>${LIMIT_EVENTS.map(e => `<tr><td class="mono">${e.t}</td><td><b>${h(e.ch)}</b></td><td>${h(e.what)}</td><td class="sub" style="white-space:normal">${h(e.act)}</td><td class="sub">${h(e.dur)}</td></tr>`).join('')}</tbody></table></div></div>`;
}
function pGuard() {
  const tab = S.guardTab === 'limit' ? 'limit' : 'prompt';
  const enabled = CHANNELS.filter(c => c.enabled).length;
  const liveP = CHANNELS.filter(c => c.enabled && guardOn(c)).length, liveL = CHANNELS.filter(c => c.enabled && limitOn(c)).length;
  const main = (on, act, icon, title, text, onText, offText, label) => `<div class="card guard-main ${on ? 'on' : ''}"><div class="card-b" style="display:flex;gap:14px;align-items:center">
      <div class="quick-i">${ic(icon, 18)}</div>
      <div style="flex:1;min-width:0"><b style="font-size:15px">${title}</b><div class="sub small" style="margin-top:2px">${text}</div><div class="mut small" style="margin-top:2px">${on ? onText : offText}</div></div>
      <span class="${on ? 'st st-good' : 'st st-off'}">${ST_IC[on ? 'good' : 'off']}${on ? '已开启' : '已关闭'}</span>${sw(on, act, '', label)}
    </div></div>`;
  return {
    t: '防破限', sub: '两道防线：一道拦住越狱类提示词，一道防止用量突破上游的限额。都是一个全局开关，再加每个渠道的单独开关。',
    body: `<div class="stack">
      <div class="grid g2">
        ${main(GUARD.on, 'guardToggle', 'shield', '提示词防护', '按配置的关键词和正则检查请求内容；匹配规则只能覆盖已知模式。', `${liveP} / ${enabled} 个启用的渠道在检查`, `全局已关，只有单独开启的 ${liveP} 个渠道在检查`, '提示词防护全局开关')}
        ${main(LIMITG.on, 'limitToggle', 'zap', '限额保护', '用量接近上游的额度、限流或并发上限时提前停止调度，不等上游报错。', `${liveL} / ${enabled} 个启用的渠道受保护，安全线 ${LIMITG.reserve}%`, `全局已关，只有单独开启的 ${liveL} 个渠道受保护`, '限额保护全局开关')}
      </div>
      <div class="bar" style="margin:0">${seg('set', 'guardTab', tab, [['prompt', '提示词防护'], ['limit', '限额保护']])}<span class="sp"></span><span class="mut small">渠道列表里也有这两个开关，带 * 的表示单独设置过</span></div>
      ${tab === 'prompt' ? guardPromptTab() : guardLimitTab()}
    </div>`,
  };
}

/* ---------- 外观：站点名称、主题、背景图 ---------- */
/* 内置背景使用渐变；自定义图片通过受权限保护的资源接口持久化。 */
const BG_PRESETS = {
  aurora: { name: '极光', image: 'radial-gradient(60% 80% at 12% 8%, #2dd4bf99 0, transparent 62%), radial-gradient(55% 75% at 88% 18%, #6366f1aa 0, transparent 62%), radial-gradient(70% 80% at 50% 100%, #0ea5e988 0, transparent 62%), linear-gradient(135deg, #0f172a, #1e293b)' },
  dawn: { name: '晨曦', image: 'radial-gradient(70% 90% at 8% 0%, #fdba74cc 0, transparent 60%), radial-gradient(60% 80% at 92% 10%, #f9a8d4cc 0, transparent 60%), radial-gradient(60% 70% at 55% 100%, #93c5fdaa 0, transparent 60%), linear-gradient(160deg, #fff7ed, #fdf2f8 60%, #eff6ff)' },
  ink: { name: '水墨', image: 'radial-gradient(45% 60% at 18% 28%, #334155aa 0, transparent 70%), radial-gradient(50% 70% at 82% 72%, #0f172acc 0, transparent 70%), radial-gradient(30% 40% at 60% 20%, #64748b88 0, transparent 70%), linear-gradient(180deg, #e5e7eb, #cbd5e1)' },
  grid: { name: '网格', image: 'linear-gradient(#64748b40 1px, transparent 1px), linear-gradient(90deg, #64748b40 1px, transparent 1px), linear-gradient(135deg, #e0e7ff, #f8fafc 55%, #ccfbf1)', size: '28px 28px, 28px 28px, cover' },
};
const BG_DEFAULT = () => ({ global: 'none', pages: {}, mask: 55, blur: 0, card: 86, side: false, custom: [] });
const BGU_DEFAULT = () => ({ global: null, pages: {}, mask: 55, blur: 0, card: 86, side: false });
function bgValue(id) {
  if (!id || id === 'none') return null;
  if (BG_PRESETS[id]) return BG_PRESETS[id];
  const c = S.bg.custom.find(x => x.id === id);
  const url=c&&safeBackgroundUrl(c.url);
  return url ? {name:c.name,image:`url("${url.replace(/["\\\n\r\f]/g,c=>encodeURIComponent(c))}")`} : null;
}
const bgName = id => !id || id === 'none' ? '不使用' : (bgValue(id) || { name: '已删除' }).name;
/* 普通用户改的是自己的一份设置，管理员改的是站点的 */
const lookUser = () => S.role === 'user';
const lookConf = () => lookUser() ? S.bgU : S.bg;
/* 站点层面某个菜单用哪张图 */
const bgSite = key => { const own = S.bg.pages[key]; return own == null ? S.bg.global : own; };
/* 实际生效的图：用户自己设了就用自己的，否则用站点的 */
function bgFor(key) {
  if (key.startsWith('user/') && S.sw.userLook) {
    const own = S.bgU.pages[key];
    if (own != null) return own;
    if (S.bgU.global != null) return S.bgU.global;
  }
  return bgSite(key);
}
function applyBg() {
  let el = $('#bg');
  if (!el) { document.body.insertAdjacentHTML('afterbegin', '<div id="bg" aria-hidden="true"></div>'); el = $('#bg'); }
  const v = bgValue(bgFor(S.role + '/' + S.page)), root = document.documentElement;
  const conf = lookUser() && S.sw.userLook ? S.bgU : S.bg;
  root.classList.toggle('has-bg', !!v);
  root.classList.toggle('bg-side', !!v && conf.side);
  el.style.backgroundImage = v ? v.image : 'none';
  el.style.backgroundSize = v && v.size ? v.size : 'cover';
  root.style.setProperty('--bg-mask', conf.mask / 100);
  root.style.setProperty('--bg-blur', conf.blur + 'px');
  root.style.setProperty('--card-a', conf.card + '%');

}
function pLook() {
  const isUser = lookUser(), conf = lookConf();
  if (isUser && !S.sw.userLook) {
    return { t: '外观', sub: '主题和背景。', body: `<div class="card"><div class="empty">管理员没有开放自定义外观，现在用的是站点统一的样子。</div></div>` };
  }
  const on = id => isUser ? (conf.global == null ? id === 'site' : conf.global === id) : conf.global === id;
  const thumb = (id, name, v, text) => `<button class="bgt ${on(id) ? 'on' : ''}" data-act="bgPick" data-v="${h(id)}" aria-pressed="${on(id)}"><span class="bgt-i" style="${v ? `background-image:${h(v.image)};background-size:${v.size || 'cover'}` : ''}">${v ? '' : `<span class="mut small">${text || '无'}</span>`}</span><span class="bgt-n">${h(name)}</span></button>`;
  const slider = (k, label, min, max, unit, hint) => `<div class="setrow"><div class="t"><b>${label}</b><small>${hint}</small></div><div class="rng"><input type="range" min="${min}" max="${max}" value="${conf[k]}" data-bgnum="${k}" data-unit="${unit}" aria-label="${label}"><output>${conf[k]}${unit}</output></div></div>`;
  const pages = (isUser ? ['user'] : ['admin', 'user']).flatMap(role => NAV[role].flatMap(g => g[1].map(p => ({ key: role + '/' + p[0], label: isUser ? p[1] : (role === 'admin' ? '管理后台' : '用户中心') + ' / ' + p[1], role }))));
  const defName = isUser ? (conf.global == null ? '站点的设置' : bgName(conf.global)) : bgName(conf.global);
  const opts = cur => `<option value="inherit" ${cur == null ? 'selected' : ''}>跟随${isUser ? '我的默认' : '全局'}（${h(defName)}）</option><option value="none" ${cur === 'none' ? 'selected' : ''}>不使用背景</option>${Object.entries(BG_PRESETS).map(([id, v]) => `<option value="${id}" ${cur === id ? 'selected' : ''}>${v.name}</option>`).join('')}${S.bg.custom.map(c => `<option value="${c.id}" ${cur === c.id ? 'selected' : ''}>${h(c.name)}</option>`).join('')}`;
  const own = Object.keys(conf.pages).length;
  const theme = `<div class="setrow"><div class="t"><b>主题</b><small>深色下背景图会更暗一些</small></div>${seg('pref', 'theme', prefs.theme, [['light', '浅色'], ['dark', '深色']])}</div>
          <div class="setrow"><div class="t"><b>强调色</b><small>按钮、选中态用的颜色</small></div>${seg('pref', 'accent', prefs.accent, [['ink', '墨黑'], ['indigo', '靛蓝'], ['teal', '青绿']])}</div>
          <div class="setrow"><div class="t"><b>形状和密度</b><small>圆角大小、表格行高</small></div><div style="display:flex;gap:6px">${seg('pref', 'shape', prefs.shape, [['crisp', '利落'], ['soft', '柔和']])}${seg('pref', 'density', prefs.density, [['cozy', '舒适'], ['compact', '紧凑']])}</div></div>`;
  return {
    t: '外观', sub: isUser ? '只影响你自己看到的样子：主题、默认背景，以及你每个菜单各自的背景。改动立即生效。' : '站点名称、主题，以及全站或单个菜单的背景图。改动立即生效，这个页面本身就是预览。',
    act: `<button class="btn" data-act="bgReset">恢复默认</button>`,
    body: `<div class="stack">
      <div class="grid g2">
        <div class="card"><div class="card-h" style="padding-bottom:6px"><h3>${isUser ? '我的主题' : '站点'}</h3></div>
          ${isUser ? '' : `<div class="setrow"><div class="t"><b>站点名称</b><small>显示在左上角和浏览器标签上</small></div><input class="inp" value="${h(S.siteName)}" data-sel="siteName" aria-label="站点名称"></div>`}
          ${theme}
          ${isUser ? '' : `<div class="setrow"><div class="t"><b>允许普通用户自定义外观</b><small>开启后，用户可以给自己的菜单换背景，只影响他自己</small></div>${sw(S.sw.userLook, 'sw', 'data-k="userLook"', '允许普通用户自定义外观')}</div>`}
        </div>
        <div class="card"><div class="card-h" style="padding-bottom:6px"><h3>可读性</h3><span class="mut small">有背景图时生效</span></div>
          ${slider('mask', '遮罩强度', 0, 90, '%', '盖在图片上的一层底色，越高文字越清楚')}
          ${slider('blur', '背景模糊', 0, 24, 'px', '把图片虚化，减少对表格的干扰')}
          ${slider('card', '卡片不透明度', 50, 100, '%', '越低越能透出背景，100% 等于不透明')}
          <div class="setrow"><div class="t"><b>侧边栏也透出背景</b><small>关闭时侧边栏保持纯色</small></div>${sw(conf.side, 'bgSide', '', '侧边栏透出背景')}</div>
        </div>
      </div>
      <div class="card"><div class="card-h"><h3>${isUser ? '我的默认背景' : '全局背景'}</h3><span class="mut small">${isUser ? '你的所有菜单默认用这一张' : '所有菜单默认用这一张，用户没有自己设置时也用它'}</span></div>
        <div class="card-b">
          <div class="bgts">${isUser ? thumb('site', '跟随站点', bgValue(S.bg.global), '站点没有设背景') : ''}${thumb('none', '不使用', null)}${Object.entries(BG_PRESETS).map(([id, v]) => thumb(id, v.name, v)).join('')}${S.bg.custom.map(c => thumb(c.id, c.name, bgValue(c.id))).join('')}</div>
          <div class="bar" style="margin:14px 0 0">
            <label class="btn">${ic('plus')}上传图片<input type="file" accept="image/*" data-bgfile="1" hidden></label>
            <input class="inp mono" style="width:340px" data-keep="bgUrl" value="${h(S.bgUrl)}" placeholder="或者填图片地址 https://" aria-label="图片地址"><button class="btn" data-act="bgUrl">使用这个地址</button>
            ${!isUser && S.bg.custom.length ? `<span class="sp"></span><button class="btn ghost danger sm" data-act="bgClear">清除自定义图片</button>` : ''}
          </div>
          <div class="hint mut small" style="margin-top:8px">上传的图片保存在服务器，刷新后仍可使用。建议用 1920×1080 以上、内容不太花的图片。</div>
        </div></div>
      <div class="card"><div class="card-h" style="padding-bottom:6px"><h3>按菜单单独设置</h3><span class="mut small">${own ? own + ' 个菜单单独设置了背景' : `现在全部跟随${isUser ? '我的默认' : '全局'}`}${isUser ? '' : '；用户中心的菜单，用户自己还可以再改'}</span><span class="sp"></span>${own ? `<button class="btn sm ghost" data-act="bgPagesReset">全部恢复跟随${isUser ? '默认' : '全局'}</button>` : ''}</div>
        <div class="tbl-wrap"><table class="tbl"><thead><tr><th>菜单</th><th>背景</th><th>实际效果</th><th></th></tr></thead><tbody>${pageSlice('look', pages).map(p => {
          const cur = conf.pages[p.key], eff = isUser ? bgFor(p.key) : bgSite(p.key), v = bgValue(eff);
          return `<tr><td>${p.label}</td><td><select class="sel" style="width:240px" data-bgpage="${p.key}" aria-label="${p.label} 的背景">${opts(cur)}</select></td>
            <td><span class="bgdot" style="${v ? `background-image:${h(v.image)};background-size:${v.size || 'cover'}` : ''}"></span><span class="sub">${h(bgName(eff))}${cur == null ? '' : '（单独设置）'}</span></td>
            <td class="act">${isUser || p.role === 'admin' ? `<a class="btn sm ghost" href="#/${p.key}">去看看${ic('chev', 14)}</a>` : ''}</td></tr>`;
        }).join('')}</tbody></table></div>${pager('look', pages.length)}</div>
      <div class="note">${ic('info')}<span>背景图会降低表格和图表的可读性。数据密集的页面（调用日志${isUser ? '' : '、统计分析'}）建议不用背景，或者把遮罩调到 60% 以上；概览、公告这类页面更适合放图。</span></div>
    </div>`,
  };
}

/* ---------- 管理员：兑换码 ---------- */
function pCodes() {
  const stc = c => c.status === 'unused' ? st('good', '可用') : c.status === 'used' ? st('off', '已使用') : st('warning', '已过期');
  return {
    t: '兑换码', sub: '线下收款后把兑换码发给对方，对方自己在用户中心兑换成余额。',
    act: `<button class="btn primary" data-act="openOv" data-t="newCode">${ic('plus')}生成兑换码</button>`,
    body: `<div class="card"><div class="tbl-wrap"><table class="tbl"><thead><tr><th>兑换码</th><th class="num">面额</th><th>状态</th><th>使用人</th><th>创建</th><th>过期</th><th></th></tr></thead><tbody>${pageSlice('codes', CODES).map(c => `<tr class="${c.status === 'unused' ? '' : 'dim'}">
      <td class="mono">${c.code}</td><td class="num">${money(c.amt)}</td><td>${stc(c)}</td><td>${h(c.by) || '<span class="mut">—</span>'}</td><td class="sub">${c.made}</td><td class="sub">${c.exp}</td>
      <td class="act">${c.status === 'unused' ? `<button class="btn sm" data-act="copy" data-copy="${c.code}">${ic('copy', 14)}复制</button><button class="btn sm ghost danger" data-act="askVoid" data-id="${c.code}">作废</button>` : ''}</td></tr>`).join('')}</tbody></table></div>${pager('codes', CODES.length)}</div>`,
  };
}

/* ---------- 管理员：设置 ---------- */
function pSettings(){return settingsPage();}
/* ---------- 用户：概览（我的用量） ---------- */
function pUsage() {
  const base = drDays('trend'), n = base.length, i0 = DAYS.indexOf(base[0]), u = me();
  const cur = scopeDays(base, MY_SHARE), prev = scopeDays(DAYS.slice(Math.max(0, i0 - n), i0), MY_SHARE);
  const kpi = periodKpi(cur, prev);
  const trend = trendCard(cur, prev, '当前周期对比上一周期');
  const daily = avg(scopeDays(lastDays(7), MY_SHARE), d => d.cost), left = daily > 0 ? Math.floor(u.balance / daily) : '—';
  const today = scopeDays(lastDays(1),1)[0];
  /* 我的模型分布：按我自己的调用日志里的比例拆分 */
  const myLogs = LOGS.filter(l => l.userId === ME && drMatch(l.t, 'trend'));
  const byModel=Object.fromEntries((periodStats('trend').models||[]).map(row=>[row.model,modelTotals(row.model,'trend')]));
  const by=S.rankBy,tot={cost:kpi.c.cost||1,req:kpi.c.req||1,tok:kpi.c.tok||1};
  const fmt = by === 'cost' ? money : by === 'req' ? v => Math.round(v).toLocaleString('en-US') : tok;
  const mix = Object.entries(byModel).map(([name, m]) => ({ name, q: name, v: m[by], tip: `<b>${h(name)}</b><hr><div class="r"><span>花费</span><span>${money(m.cost)}</span></div><div class="r"><span>token</span><span>${tok(m.tok)}</span></div><div class="r"><span>请求数</span><span>${Math.round(m.req).toLocaleString('en-US')}</span></div><div class="r"><span>占比</span><span>${(m[by] / tot[by] * 100).toFixed(0)}%</span></div>` })).sort((a, b) => b.v - a.v);
  /* 模型健康：合并这个模型路由里所有可用渠道，用户看不到具体渠道名 */
  const M_ST = [['critical', '暂不可用'], ['warning', '波动'], ['good', '正常']];
  const mh = MODELS.filter(m => m.enabled !== false).map(m => {
    const ids = (m.routes || []).flat().map(x => x.channel_id).filter(id => chan(id) && chUsable(chan(id)));
    /* 没有可用线路就是不可用；有线路不稳定就是波动 */
    return { m, bs: ownModelHealth(m.name), lv: m.available === true ? 2 : m.available === false ? 0 : !ids.length ? 0 : ids.some(id => chan(id).status === 'degraded') ? 1 : 2 };
  });
  mh.sort((a, b) => a.lv - b.lv || (byModel[b.m.name] ? 1 : 0) - (byModel[a.m.name] ? 1 : 0));
  const mine = KEYS.filter(k => k.userId === ME);
  const near = mine.filter(k => k.on && k.limit && k.used / k.limit >= 0.75);
  const recent = myLogs.slice(0, 8), tk = tokOf(cur);
  return {
    t: '概览', sub: `欢迎回来，${h(u.name)}。你的模型、用量和余额都在这里。`,
    act: dateRange('trend') + `<a class="btn" href="#/user/setup">${ic('terminal')}接入指南</a>`,
    body: `<div class="stack">
      ${quick('所有模型，一个入口。', '为每个应用创建一把密钥，从同一个余额结算。', [['创建密钥', '#/user/keys', 'key'], ['接入指南', '#/user/setup', 'terminal'], ['兑换余额', '#/user/wallet', 'wallet']])}
      <div class="grid g6">${kpi.tiles}</div>
      <div class="grid g21">
        ${trend}
        <div class="stack">
          <div class="card bal"><div class="card-b">
            <div style="display:flex;align-items:center;gap:8px"><span class="sub">${ic('wallet', 15)}</span><span class="sub">我的可用余额</span><span class="sp"></span><span class="mut small">USD</span></div>
            <div class="hero" style="font-size:40px;margin:8px 0 6px">${money(u.balance)}</div>
            <div class="sub small">${mine.filter(k => k.on).length} 把有效密钥共用这个余额 · 本月已花 ${money(u.month)}</div>
            <div class="sub small" style="margin-top:2px">按最近 7 天平均每天 ${money(daily)}，约可用 <b>${left} 天</b></div>
            ${u.balance < 5 ? `<div class="note" style="margin-top:10px">${st('warning', '')}<span>余额偏低，用完后请求会被拒绝。</span></div>` : ''}
            <div style="display:flex;gap:8px;margin-top:12px;align-items:center"><a class="btn primary" href="#/user/wallet">${ic('plus')}兑换余额</a><span class="sp"></span><a class="btn ghost sm" href="#/user/wallet">入账记录${ic('chev', 14)}</a></div>
          </div></div>
          <div class="card"><div class="card-h"><h3>今天</h3><span class="mut small">${ymd(NOW)}</span></div>
            <div class="card-b"><div class="mgrid" style="grid-template-columns:repeat(2,minmax(0,1fr))">
              <div><span class="sub small">花费</span><b>${money(today.cost)}</b></div><div><span class="sub small">请求数</span><b>${today.req.toLocaleString('en-US')}</b></div>
              <div><span class="sub small">token</span><b>${tok(today.tok)}</b></div><div><span class="sub small">输出速度</span><b>${fmtTps(today.tps)}</b></div>
            </div></div></div>
        </div>
      </div>
      <div class="grid g2">
        <div class="card"><div class="card-h"><h3>模型健康</h3><span class="mut small">最近 24 小时的本人调用；右侧是服务端报告的可用状态</span><span class="sp"></span><a class="btn ghost sm" href="#/user/setup">模型和价格${ic('chev', 14)}</a></div>
          <div class="hlist">${mh.map(x => healthRow(x.m.name, byModel[x.m.name] ? `我用过 ${byModel[x.m.name].req} 次` : '还没用过', x.bs, false, null, st(...M_ST[x.lv]))).join('')}</div>
          ${healthLegend(false)}</div>
        <div class="stack"><div class="card"><div class="card-h"><h3>我的模型分布</h3><span class="sp"></span>${seg('set', 'rankBy', by, [['cost', '花费'], ['tok', 'token'], ['req', '请求数']])}</div>
          <div class="card-b">${mix.length ? rank(mix, fmt) : '<div class="empty">这段时间还没有调用</div>'}</div></div>
          <div class="card"><div class="card-h"><h3>token 构成</h3><span class="mut small">${drRange('trend').label}共 ${tok(tokAll(tk))}</span></div>
            <div class="card-b">${segBar(TOK_SERIES.map(s => ({ name: s.name, v: tk[s.k], c: s.c })), tok)}
              <div class="mgrid" style="margin-top:14px;grid-template-columns:repeat(2,minmax(0,1fr))"><div><span class="sub small">缓存命中率</span><b>${cacheRate(tk).toFixed(1)}%</b></div><div><span class="sub small">输入</span><b>${tok(tk.tin)}</b></div><div><span class="sub small">输出（含推理 ${tok(tk.treason)}）</span><b>${tok(tk.tout)}</b></div><div><span class="sub small">缓存读 / 写</span><b>${tok(tk.tcache)} / ${tok(tk.tcw)}</b></div></div>
              <div class="mut small" style="margin-top:10px">缓存读取按照模型配置的独立价格计费。</div></div></div>
        </div>
      </div>
      <div class="card"><div class="card-h"><h3>我的密钥</h3><span class="mut small">${drRange('trend').label}的用量${near.length ? ` · ${near.length} 把接近额度上限` : ''}</span><span class="sp"></span><a class="btn ghost sm" href="#/user/keys">管理密钥${ic('chev', 14)}</a></div>
        <div class="tbl-wrap" style="margin-top:6px"><table class="tbl"><thead><tr><th>密钥</th><th>可用模型</th><th class="num">请求数</th><th class="num">token</th><th class="num">输出速度</th><th class="num">花费</th><th>额度</th><th>最近使用</th><th>状态</th></tr></thead><tbody>${mine.map(k => {
          const ks = keyStats(k.id, 'trend'), pc = k.limit ? Math.min(100, k.used / k.limit * 100) : 0;
          return `<tr class="click ${k.on ? '' : 'dim'}" tabindex="0" data-act="drill" data-q="${h(k.name)}"><td class="cell2"><b>${h(k.name)}</b><small class="mono">${h(keyMask(k, '…'))}</small></td><td class="sub">${h(k.models)}</td>
            <td class="num">${ks.n}</td><td class="num">${tok(tokAll(ks.tok))}</td><td class="num">${fmtTps(ks.tps)}</td><td class="num">${money(ks.cost)}</td>
            <td><div class="quota"><div class="r"><span class="mono">${money(k.used)} <span class="mut">/ ${k.limit ? money(k.limit) : '不限'}</span></span>${k.limit ? `<span class="mut">${pc.toFixed(0)}%</span>` : ''}</div>${k.limit ? `<div class="meter" style="--mc:${pc >= 90 ? 'var(--critical)' : pc >= 75 ? 'var(--warning)' : 'var(--s1)'}"><i style="width:${pc}%"></i></div>` : ''}</div></td>
            <td class="sub">${k.last}</td><td>${k.on ? st('good', '启用') : st('off', '已停用')}</td></tr>`;
        }).join('')}</tbody></table></div></div>
      <div class="card"><div class="card-h"><h3>最近调用</h3><span class="mut small">每一次请求都有迹可循</span><span class="sp"></span><a class="btn ghost sm" href="#/user/logs">全部日志${ic('chev', 14)}</a></div>
        <div style="margin-top:8px">${recentTable(recent, false)}</div></div>
    </div>`,
  };
}

/* ---------- 管理员：错误提示（改写上游报错） ---------- */
const ERR_HIST = {};
function pErr() {
  const res = S.errorPreview ? {text: S.errorPreview.text, rule:S.errorPreview.rule_name ? {name:S.errorPreview.rule_name}:null, hidden:0} : {text:'点击“改写”运行服务端规则与脱敏检查。',rule:null,hidden:0};
  const fails = D.errorHistory.slice(0,20);
  const custom = ERR_RULES.filter(r => r.custom).length;
  return {
    t: '错误提示', sub: '上游的报错常常带着它的地址、组织 ID 甚至密钥片段。在这里把它们改写成你自己的说法，再返回给客户端。',
    act: `<button class="btn primary" data-act="openOv" data-t="err" data-id="new">${ic('plus')}添加规则</button>`,
    body: `<div class="stack">
      <div class="card guard-main ${ERRMSG.on ? 'on' : ''}"><div class="card-b" style="display:flex;gap:14px;align-items:center">
        <div class="quick-i">${ic('alert', 18)}</div>
        <div style="flex:1;min-width:0"><b style="font-size:15px">改写上游报错</b><div class="sub small" style="margin-top:2px">${ERRMSG.on ? `已开启，${ERR_RULES.filter(r => r.on).length} 条规则在生效。客户端看到的是改写后的内容，脱敏后的上游报错仅管理员可见。` : '定制文案已关闭，基础脱敏仍然生效。'}</div></div>
        <span class="${ERRMSG.on ? 'st st-good' : 'st st-off'}">${ST_IC[ERRMSG.on ? 'good' : 'off']}${ERRMSG.on ? '已开启' : '已关闭'}</span>${sw(ERRMSG.on, 'errSw', 'data-k="on"', '改写上游报错')}
      </div></div>
      <div class="grid g2">
        <div class="card"><div class="card-h" style="padding-bottom:6px"><h3>通用设置</h3></div>
          <div class="setrow"><div class="t"><b>隐藏上游地址</b><small>密钥与认证信息始终脱敏；可选择是否同时隐藏上游 URL</small></div>${sw(ERRMSG.hideUrl, 'errSw', 'data-k="hideUrl"', '隐藏上游地址')}</div>
          <div class="setrow"><div class="t"><b>给管理员保留脱敏后的上游报错</b><small>写进调用日志，只有管理员能看，方便排查</small></div>${sw(ERRMSG.keepRaw, 'errSw', 'data-k="keepRaw"', '保留原始报错')}</div>
          <div class="setrow"><div class="t"><b>请求 ID 后缀</b><small>规则里勾了「附请求 ID」时拼在后面，用 {request_id} 占位</small></div><input class="inp" style="width:240px" value="${h(ERRMSG.suffix)}" data-ecfg="suffix" aria-label="请求 ID 后缀"></div>
          <div class="card-b"><div class="note">${ic('info')}<span>${h(ERRMSG.note)}没有命中规则时由服务端生成默认错误提示。</span></div></div>
        </div>
        <div class="card"><div class="card-h" style="padding-bottom:6px"><h3>试一下</h3><span class="mut small">粘贴一段上游报错，看客户端会收到什么</span></div>
          <div class="card-b" style="display:grid;gap:10px">
            <div style="display:grid;grid-template-columns:110px minmax(0,1fr);gap:10px">
              <div class="field"><label>状态码</label><input class="inp mono" id="err-code" value="${h(S.errCode)}" inputmode="numeric"></div>
              <div class="field"><label>上游返回的内容</label><textarea class="inp ta mono" id="err-sample" rows="3">${h(S.errSample)}</textarea></div>
            </div>
            <div><button class="btn" data-act="errTest">${ic('zap', 14)}改写</button></div>
            <div class="field"><label>客户端收到的</label><div class="reveal err-out" style="font-family:var(--font);font-size:13.5px">${h(res.text)}</div>
              <div class="hint err-hint">${res.rule ? `命中规则「${h(res.rule.name)}」` : '未命中定制规则'}${res.hidden ? `，另外抹掉了 ${res.hidden} 处地址或内部标识` : ''}</div></div>
          </div></div>
      </div>
      <div class="card"><div class="card-h"><h3>改写规则</h3><span class="mut small">当前共 ${ERR_RULES.length} 条${custom ? `，其中 ${custom} 条是你加的` : ''}</span></div>
        <div class="tbl-wrap" style="margin-top:8px"><table class="tbl"><thead><tr><th>规则</th><th>匹配方式</th><th>匹配内容</th><th>返回给客户端</th><th>附请求 ID</th><th>启用</th><th></th></tr></thead><tbody>${pageSlice('errs', ERR_RULES).map(r => `<tr class="${r.on ? '' : 'dim'}">
          <td class="cell2"><b>${h(r.name)}</b><small>${r.custom ? '自己添加' : '已配置规则'}${r.hide ? ' · 抹掉匹配到的内容' : ''}</small></td>
          <td><span class="tag line">${r.kind}</span></td><td class="mono" style="max-width:260px;overflow:hidden;text-overflow:ellipsis" title="${h(r.match)}">${h(r.match)}</td>
          <td style="white-space:normal;min-width:260px">${h(r.reply)}</td>
          <td class="sub">${r.hide ? '<span class="mut">—</span>' : r.keepId ? '是' : '否'}</td>
          <td>${sw(r.on, 'errRuleToggle', `data-id="${r.id}"`, '启用 ' + r.name)}</td>
          <td class="act"><button class="btn sm" data-act="openOv" data-t="err" data-id="${r.id}">编辑</button><button class="btn sm ghost danger" data-act="errDel" data-id="${r.id}">删除</button></td></tr>`).join('')}</tbody></table></div>${pager('errs', ERR_RULES.length)}</div>
      <div class="card"><div class="card-h" style="padding-bottom:6px"><h3>最近的改写</h3><span class="mut small">左边是上游原话，右边是客户端实际收到的。点一行看请求详情</span></div>
        <div class="tbl-wrap"><table class="tbl"><thead><tr><th>时间</th><th>状态码</th><th>上游原始报错</th><th>返回给客户端</th><th>命中规则</th></tr></thead><tbody>${fails.length?fails.map(e=>`<tr ${e.request_id?`class="click" tabindex="0" data-act="openOv" data-t="log" data-id="${e.request_id}"`:''}><td class="mono">${h(D.time(e.created_at))}</td><td class="mono">${e.status_code}</td><td class="mono small" style="white-space:normal;max-width:420px;overflow-wrap:anywhere">${h(e.original_redacted||'未保留上游报错')}</td><td style="white-space:normal;max-width:380px">${h(e.client_text)}</td><td class="sub">${h(e.rule_name||'默认文案')}</td></tr>`).join(''):'<tr><td colspan="5" class="empty">尚无错误改写记录</td></tr>'}</tbody></table></div></div>
    </div>`,
  };
}

/* ---------- 用户：我的钱包 ---------- */
function pWallet() {
  const u = me(), daily = avg(scopeDays(lastDays(7), MY_SHARE), d => d.cost), left = daily > 0 ? Math.floor(u.balance / daily) : '—';
  const today = scopeDays(lastDays(1), MY_SHARE)[0];
  const methods = [['alipay', '支付宝'], ['wechat', '微信支付'], ['stripe', 'Stripe']].filter(m => PAY[m[0]]);
  const rows = LEDGER.filter(x => S.walletType === 'all' || x.kindGroup === S.walletType || x.type === S.walletType);
  const totalIn = sum(LEDGER.filter(x => x.kindGroup === 'recharge'), x => x.amt);
  const bpc = u.budget ? Math.min(100, u.month / u.budget * 100) : 0;
  const amt = +S.payAmt || 0;
  return {
    t: '我的钱包', sub: '余额、充值、预算提醒和每一笔入账与扣费。余额以美元计，按实际用量扣除。',
    body: `<div class="stack">
      <div class="grid g21">
        <div class="card bal"><div class="card-b">
          <div style="display:flex;align-items:center;gap:8px"><span class="sub">${ic('wallet', 15)}</span><span class="sub">可用余额</span><span class="sp"></span><span class="mut small">USD</span></div>
          <div class="hero" style="margin:8px 0 14px">${money(u.balance)}</div>
          <div class="mgrid">
            <div><span class="sub small">今日消费</span><b>${money(today.cost)}</b></div>
            <div><span class="sub small">本月消费</span><b>${money(u.month)}</b></div>
            <div><span class="sub small">累计充值</span><b>${money(totalIn)}</b></div>
            <div><span class="sub small">预计还能用</span><b>${left} 天</b></div>
          </div>
          ${u.balance < u.notifyBelow ? `<div class="note" style="margin-top:14px">${st('warning', '')}<span>余额已经低于你设的提醒线 ${money(u.notifyBelow)}。用完后请求会被拒绝。</span></div>` : `<div class="hint mut small" style="margin-top:12px">按最近 7 天平均每天 ${money(daily)} 估算。冻结金额 ${money(u.reserved)}（请求进行中的预扣会显示在这里）。</div>`}
        </div></div>
        <div class="card"><div class="card-h"><h3>充值</h3><span class="mut small">${methods.length ? '在线支付或兑换码' : '目前只支持兑换码'}</span></div>
          <div class="card-b" style="display:grid;gap:12px">
            ${methods.length ? `<div class="field"><span class="flabel">充值金额（美元）</span><div class="amts">${[10, 20, 50, 100].map(v => `<button class="amt ${amt === v ? 'on' : ''}" data-act="set" data-k="payAmt" data-v="${v}">$${v}</button>`).join('')}<input class="inp mono" style="width:110px" value="${[10, 20, 50, 100].includes(amt) ? '' : h(S.payAmt)}" data-sel="payAmt" placeholder="其他金额" inputmode="decimal" aria-label="其他金额"></div></div>
              <div class="field"><span class="flabel">支付方式</span>${seg('set', 'payBy', methods.some(m => m[0] === S.payBy) ? S.payBy : methods[0][0], methods)}</div>
              <div><button class="btn primary" data-act="payGo">${ic('plus')}去支付 ${amt ? money(amt) : ''}</button></div>
              <div style="border-top:1px solid var(--line)"></div>` : `<div class="note">${ic('info')}<span>在线支付还没有开通。现在可以用兑换码充值，或者联系管理员直接给你加余额。</span></div>`}
            <form data-form="redeem" style="display:grid;gap:8px"><div class="field"><label>兑换码</label><div style="display:flex;gap:8px"><input class="inp mono" name="code" placeholder="RL-XXXX-XXXX-XXXX" autocomplete="off"><button class="btn ${methods.length ? '' : 'primary'}">兑换</button></div>
              ${S.redeemErr ? `<div class="err" role="alert">${h(S.redeemErr)}</div>` : '<div class="hint">兑换码由管理员发放，兑换后立即到账。</div>'}</div></form>
          </div></div>
      </div>
      <div class="grid g2">
        <div class="card"><div class="card-h" style="padding-bottom:6px"><h3>预算和提醒</h3><span class="mut small">只是提醒，不会拦截请求</span></div>
          <div class="setrow"><div class="t"><b>每月预算</b><small>本月已用 ${money(u.month)}${u.budget ? `，占 ${bpc.toFixed(0)}%` : ''}。填 0 表示不设预算</small></div><div class="rate"><span class="mut">$</span><input class="inp mono" value="${u.budget}" data-ubudget="1" inputmode="decimal" aria-label="每月预算"></div></div>
          ${u.budget ? `<div class="card-b" style="padding-top:0"><div class="meter" style="--mc:${bpc >= 90 ? 'var(--critical)' : bpc >= 75 ? 'var(--warning)' : 'var(--s1)'}"><i style="width:${bpc}%"></i></div></div>` : ''}
          <div class="setrow"><div class="t"><b>余额提醒线</b><small>余额低于这个数时提醒我</small></div><div class="rate"><span class="mut">$</span><input class="inp mono" value="${u.notifyBelow}" data-unotify="1" inputmode="decimal" aria-label="余额提醒线"></div></div>
          <div class="setrow"><div class="t"><b>邮件提醒</b><small>发到 ${h(u.email)}，每天最多一封</small></div>${sw(S.sw.walletMail, 'sw', 'data-k="walletMail"', '邮件提醒')}</div>
        </div>
        <div class="card"><div class="card-h"><h3>充值订单</h3><span class="mut small">在线支付的订单</span></div>
          ${ORDERS.length ? `<div class="tbl-wrap" style="margin-top:8px"><table class="tbl"><thead><tr><th>订单号</th><th>时间</th><th>方式</th><th class="num">金额</th><th>状态</th></tr></thead><tbody>${ORDERS.map(o => `<tr><td class="mono">${o.id}</td><td class="mono">${o.t}</td><td>${o.by}</td><td class="num">${money(o.amt)}</td><td>${st('warning', o.status)}</td></tr>`).join('')}</tbody></table></div>`
          : `<div class="empty">${methods.length ? '还没有订单' : '在线支付开通后，订单会显示在这里'}</div>`}</div>
      </div>
      <div class="card"><div class="card-h"><h3>账单明细</h3><span class="mut small">每笔变更来自账本，消费关联对应请求</span><span class="sp"></span>${seg('set', 'walletType', S.walletType, [['all', '全部'], ['recharge', '充值'], ['usage', '消费'], ['adjustment', '调整']])}<button class="btn sm" data-act="todo" data-todo="ledger">导出</button></div>
        ${rows.length ? `<div class="tbl-wrap" style="margin-top:8px"><table class="tbl"><thead><tr><th>时间</th><th>类型</th><th class="num">金额</th><th class="num">变动后余额</th><th>说明</th></tr></thead><tbody>${pageSlice('ledger', rows).map(x => `<tr><td class="mono">${x.t}</td><td><span class="tag ${x.kindGroup === 'usage' ? '' : 'line'}">${x.type}</span></td><td class="num">${x.amt > 0 ? '+' : ''}${money(x.amt)}</td><td class="num">${money(x.bal)}</td><td class="sub">${h(x.note)}</td></tr>`).join('')}</tbody></table></div>${pager('ledger', rows.length)}` : '<div class="empty">没有这一类的记录</div>'}</div>
    </div>`,
  };
}

/* ---------- 接入指南 ---------- */
function pSetup() {
  const mine = KEYS.filter(k => k.userId === ME && k.on), k = mine.find(x => x.id === S.cfgKey) || mine[0];
  const B = S.cfg.baseUrl, V = S.cfg.openaiPath;
  const patterns = (k?.raw?.model_patterns || []).filter(Boolean);
  const restricted = patterns.length > 0 && !patterns.includes('*');
  const matchPat = (name, pat) => new RegExp('^' + pat.replace(/[.+^${}()|[\]\\]/g, '\\$&').replace(/\*/g, '.*').replace(/\?/g, '.') + '$', 'i').test(name);
  const rows = MODELS.filter(m => m.enabled !== false && (!restricted || patterns.some(pat => matchPat(m.name, pat))));
  const selectedModel = rows.find(m => !m.raw.config?.image_generation)?.name || '<对话模型名>';
  const keyPlaceholder = k ? `<你的密钥:${keyMask(k, '…')}>` : '<你的密钥>';
  const T = {
    claude: ['Claude Code', '把下面的内容合并进 ~/.claude/settings.json，然后重启 Claude Code。', `{\n  "env": {\n    "ANTHROPIC_BASE_URL": "${B}",\n    "ANTHROPIC_AUTH_TOKEN": "${keyPlaceholder}"\n  }\n}`],
    codex: ['Codex CLI', '把下面的内容写进 ~/.codex/config.toml，并把密钥放进环境变量 RELAY_API_KEY。', `model_provider = "relay"\nmodel = "${selectedModel}"\n\n[model_providers.relay]\nname = "${S.siteName}"\nbase_url = "${B}${V}"\nenv_key = "RELAY_API_KEY"\nwire_api = "responses"`],
    sdk: ['OpenAI SDK', '任何支持自定义 Base URL 的 OpenAI 兼容客户端都可以这样接。', `from openai import OpenAI\n\nclient = OpenAI(base_url="${B}${V}", api_key="${keyPlaceholder}")\nresp = client.chat.completions.create(\n    model="${selectedModel}",\n    messages=[{"role": "user", "content": "你好"}],\n)\nprint(resp.choices[0].message.content)`],
    gemini: ['Gemini / CCS', 'CCS 的 Gemini 类型使用站点根地址作为 Base URL；密钥填本站用户 API Key。先获取模型列表，再选择公开模型名。流式请求使用 :streamGenerateContent?alt=sse。', `# Base URL: ${B}\n# 获取模型列表\ncurl '${B}/v1beta/models?pageSize=1000' \\\n  -H 'x-goog-api-key: ${keyPlaceholder}'\n\n# 生成内容\ncurl '${B}/v1beta/models/${encodeURIComponent(selectedModel)}:generateContent' \\\n  -H 'x-goog-api-key: ${keyPlaceholder}' \\\n  -H 'Content-Type: application/json' \\\n  -d '{"contents":[{"role":"user","parts":[{"text":"你好"}]}]}'`],
    curl: ['curl', '用来快速确认密钥和网络是否可用。', `curl ${B}${V}/chat/completions \\\n  -H "Authorization: Bearer ${keyPlaceholder}" \\\n  -H "Content-Type: application/json" \\\n  -d '{"model":"${selectedModel}","messages":[{"role":"user","content":"你好"}]}'`],
  };
  const [, intro, code] = T[S.cfgTab];
  const addr = (label, val) => `<div class="setrow"><div class="t"><b>${label}</b><small class="mono">${h(val)}</small></div><button class="btn sm" data-act="copy" data-copy="${h(val)}">${ic('copy', 14)}复制</button></div>`;
  return {
    t: '接入指南', sub: '选一把密钥和一个客户端，复制配置即可。地址由管理员在「设置 → 站点与地址」里配置，这里是替换后的实际值。',
    body: `<div class="stack">
      <div class="grid g2">
        <div class="card"><div class="card-h" style="padding-bottom:6px"><h3>接入地址</h3><span class="mut small">${h(S.siteName)}</span></div>
          ${addr('Anthropic 原生协议', B)}
          ${addr('OpenAI 兼容协议', B + V)}
          ${addr('Gemini 原生协议（CCS Base URL）', B)}
          ${addr('OpenAI / Anthropic 模型列表', B + V + '/models')}
          ${addr('Gemini 模型列表', B + '/v1beta/models')}
          <div class="setrow"><div class="t"><b>当前使用的密钥</b><small>${k ? `已选「${h(k.name)}」（${h(keyMask(k, '…'))}）· ${restricted ? `限用 ${rows.length} 个模型` : '全部可用模型'}` : '还没有启用中的密钥，请先在「我的密钥」创建'}</small></div>${mine.length ? `<select class="sel sel-lg" data-sel="cfgKey" aria-label="当前使用的密钥">${mine.map(x => `<option value="${x.id}" ${x === k ? 'selected' : ''}>${h(x.name)}（${h(keyMask(x, '…'))}）</option>`).join('')}</select>` : `<a class="btn sm primary" href="#/user/keys">去创建密钥</a>`}</div>
        </div>
        <div class="card"><div class="card-h" style="padding-bottom:6px"><h3>客户端配置</h3>${k ? `<span class="tag mono">${h(keyMask(k, '…'))}</span>` : ''}</div>
          <div class="card-b" style="display:grid;gap:12px">
            <div class="bar" style="margin:0">${seg('set', 'cfgTab', S.cfgTab, Object.entries(T).map(([key, v]) => [key, v[0]]))}</div>
            <p class="sub" style="margin:0">${intro}</p>
            <div class="code"><pre>${h(code)}</pre><button class="btn sm" data-act="copy" data-copy="${h(code)}">${ic('copy', 14)}复制</button></div>
            <div class="note">${ic('info')}<span>上方代码使用密钥前缀占位；可直接${k ? `<button type="button" class="btn sm ghost" data-act="copyKey" data-id="${k.id}" style="margin:0 4px">${ic('copy', 13)}复制所选密钥</button>` : '在「我的密钥」复制完整密钥'}替换占位符。</span></div>
          </div></div>
      </div>
      <div class="card"><div class="card-h"><h3>${restricted ? `该密钥可用的模型（${rows.length}）` : '你能用的模型'}</h3><span class="mut small">这里是简表，完整的线路和用量看「模型」</span><span class="sp"></span><a class="btn ghost sm" href="#/user/models">模型详情${ic('chev', 14)}</a></div>
        <div class="tbl-wrap"><table class="tbl"><thead><tr><th>模型名</th><th>分组</th><th>能力</th><th class="num">输入</th><th class="num">输出</th><th class="num">缓存读取</th><th></th></tr></thead><tbody>${rows.map(m => `<tr><td class="cell2"><b class="mono">${m.name}</b></td><td class="sub">${h(groupOf(m).name)} ×${groupOf(m).rate}</td><td><div class="tags">${m.caps.map(c => `<span class="tag">${c}</span>`).join('')}</div></td><td class="num">${m.raw.config?.image_generation?'按张':money(priceOf(m, 0))}</td><td class="num">${m.raw.config?.image_generation?imageStartingPrice(m):money(priceOf(m, 1))}</td><td class="num">${m.raw.config?.image_generation?'—':money(priceOf(m, 2))}</td><td class="act"><button class="btn sm ghost" data-act="copy" data-copy="${m.name}">${ic('copy', 14)}复制模型名</button></td></tr>`).join('')}</tbody></table></div></div>
    </div>`,
  };
}

/* ---------- 调试台（按真实客户端发请求） ---------- */
const CLIENTS = {
  auto: ['自动（按渠道要求）', ''],
  'claude-code': ['Claude Code', 'claude-cli/2.1.0 (external, cli)'],
  codex: ['Codex CLI', 'codex-cli/0.42.0'],
  cursor: ['Cursor', 'cursor/0.45.3'],
  'openai-sdk': ['OpenAI SDK', 'openai-python/1.40.0'],
  'gemini-cli': ['Gemini CLI', 'GeminiCLI/0.1.0'],
  curl: ['curl', 'curl/8.6.0'],
  custom: ['自定义 UA', ''],
};
const UPSTREAM_CLIENTS = ['claude-code', 'codex', 'cursor', 'openai-sdk', 'gemini-cli', 'curl'];
const clientName = id => id?.startsWith('custom:')?'自定义 UA':(CLIENTS[id?.split('@')[0]]||CLIENTS.auto)[0]+(id?.includes('@')?' '+id.split('@')[1]:'');
function clientParts(value=''){
  if(value.startsWith('custom:'))return {kind:'custom',version:'',ua:value.slice(7)};
  const [kind,version]=value.split('@'),ua=CLIENTS[kind]?.[1]||'';
  return {kind:UPSTREAM_CLIENTS.includes(kind)?kind:'',version:version??ua.split('/')[1]?.split(' ')[0]??'',ua};
}
function clientUserAgent(value){
  const p=clientParts(value);
  if(p.kind==='custom')return p.ua;
  return p.ua.replace(/\/[^ ]+/, '/'+p.version);
}
function clientPicker(scope,value='',fallback='跟随原请求'){
  const p=clientParts(value),isPlay=scope==='play',name=isPlay?'play_client':'upstream_client';
  return `<div class="stack full client-picker" data-client-picker="${scope}" style="gap:8px">
    <input type="hidden" name="${name}" value="${h(value)}" data-client-value>
    ${field(isPlay?'请求客户端':'上游请求客户端',`<select class="sel" data-client-kind><option value="" ${p.kind?'':'selected'}>${h(fallback)}</option>${UPSTREAM_CLIENTS.map(id=>`<option value="${id}" ${p.kind===id?'selected':''}>${h(CLIENTS[id][0])}</option>`).join('')}<option value="custom" ${p.kind==='custom'?'selected':''}>自定义完整 User-Agent</option></select>`)}
    <div data-client-fields>${clientVersionFields(p)}</div>
    <div class="hint" data-client-preview>${p.kind?'将发送：'+h(clientUserAgent(value)):'沿用实际请求的客户端设置。'}</div>
    <div class="hint" data-client-status aria-live="polite"></div>
    <div class="hint">${isPlay?'手动选择仅覆盖本次调试，优先于模型和渠道。请求协议须单独选择。':scope==='model'?'模型设置优先于渠道；留空继承渠道或原请求。':'应用于转发、模型拉取和探测；模型单独配置时优先。'}获取最新版后使用查到的具体版本，后续可再次更新。</div>
  </div>`;
}
function clientVersionFields(p){
  if(!p.kind)return '';
  if(p.kind==='custom')return field('完整 User-Agent',`<input class="inp mono" data-client-ua maxlength="512" value="${h(p.ua)}" placeholder="例如 MyClient/3.2 (Linux)">`);
  return `<div class="ch-inline-add">${field('客户端版本',`<input class="inp mono" data-client-version maxlength="64" value="${h(p.version)}" placeholder="输入版本号，例如 2.3.4">`)}<button class="btn sm" type="button" data-act="latestClientVersion">获取并使用最新版</button></div>`;
}
/* 渠道要求什么客户端，调试台里就按什么客户端发，免得被上游按指纹拒掉 */
function simpleImageConfig(config){return config?.mode==='passthrough';}
function imagePlayConfig(model,protocol){
  const config=model?.raw.config?.image_generation;if(!simpleImageConfig(config))return config;
  const api=config.provider==='gemini'?'gemini':protocol||S.playImageAPI||'images';
  return {...config,max_images:api==='responses'||api==='gemini'?1:(config.max_images||1),
    editing:{max_input_images:4,masks:['images','image_edits'].includes(api)},
    conversation:['responses','gemini'].includes(api)?{max_turns:4}:null,
    responses:api==='responses'?{}:null,
    variants:[{size:'',quality:'',aspect_ratio:'',price_micros:config.price_micros,edit_price_micros:config.edit_price_micros??config.price_micros}]};
}
function modelInstructions(model){
  if(!model?.desc)return '';
  return `<details class="model-instructions"><summary>模型使用说明与参数示例</summary><pre>${h(model.desc)}</pre><button type="button" class="btn sm" data-act="copy" data-copy="${h(model.desc)}">复制说明</button></details>`;
}
function imageRetailMicros(variant,model,editing=false){
  const rate=Math.round(groupOf(model).rate*1e6);
  return Number((BigInt(editing?variant.edit_price_micros:variant.price_micros)*BigInt(rate)+999999n)/1000000n);
}
function imageAmount(micros){return '$'+(Number(micros)/1e6).toFixed(6);}
function imageVariantLabel(variant){return [variant.size,variant.quality,variant.aspect_ratio].filter(Boolean).join(' · ')||'参数由调用方指定';}
function imageStartingPrice(model){
  const variants=imagePlayConfig(model).variants;
  return imageAmount(Math.min(...variants.map(v=>imageRetailMicros(v,model))))+(simpleImageConfig(model.raw.config.image_generation)?' / 张':' / 张起');
}
function imagePriceTable(model){
  const config=imagePlayConfig(model);
  return `<div class="sec-t">图片价格（美元 / 张）</div><div class="tbl-wrap"><table class="tbl"><thead><tr><th>规格</th><th class="num">标价</th><th class="num">用户实付单价</th>${config.editing?'<th class="num">编辑实付单价</th>':''}</tr></thead><tbody>${config.variants.map(v=>`<tr><td>${simpleImageConfig(config)?'统一价格（所有规格）':h(imageVariantLabel(v))}</td><td class="num mono">${imageAmount(v.price_micros)}</td><td class="num mono">${imageAmount(imageRetailMicros(v,model))}</td>${config.editing?`<td class="num mono">${imageAmount(imageRetailMicros(v,model,true))}</td>`:''}</tr>`).join('')}</tbody></table></div><p class="hint">按实际返回图片数结算，附带文字包含在图片价内。每次最多 ${config.max_images} 张，非流式返回。</p>`;
}
function imageLogUsage(log,admin){
  const spec=log.imageSpec||{};
  return `<dl class="dl"><dt>计费方式</dt><dd>按完整返回图片数</dd><dt>操作</dt><dd>${spec.operation==='edit'?'图片编辑':'文生图'}</dd>${spec.max_turns>1?`<dt>对话轮次</dt><dd>第 ${spec.turn||1} 轮</dd>`:''}<dt>参考图片</dt><dd>${spec.input_images||0} 张${spec.mask?'，含遮罩':''}</dd><dt>图片规格</dt><dd>${h(imageVariantLabel(spec))}</dd><dt>请求 / 返回</dt><dd>${spec.requested??'—'} / ${log.images} 张</dd><dt>每张标价</dt><dd>${imageAmount(spec.price_micros||0)}</dd><dt>分组倍率</dt><dd>×${log.rate}</dd><dt>实际扣费</dt><dd data-testid="image-billed">${imageAmount(log.raw.billed_micros)}</dd>${admin?`<dt>渠道成本</dt><dd>${imageAmount(log.raw.cost_micros)}</dd>`:''}</dl><p class="hint">图片按张计价，上游报告的 token 不再重复收费。日志不保存图片内容。</p>`;
}
function imagePlayOptions(model){
  const config=imagePlayConfig(model),editing=S.playContinue||S.playImageOperation==='edit';
  if(!config)return '<div class="note">暂无生图模型。请先在「模型与路由」添加生图模型、规格价格和渠道路由。</div>';
  if(simpleImageConfig(config)){
    const jsonMode=S.playRequestMode==='json';
    return `${config.provider==='openai'?field('调用接口',`<select class="sel" data-sel="playImageAPI" ${S.playing?'disabled':''}>${[['images','Images 生成 / 编辑'],['responses','Responses 图片工具']].map(([value,label])=>`<option value="${value}" ${(S.playImageAPI||'images')===value?'selected':''}>${label}</option>`).join('')}</select>`):'<p class="hint">Gemini GenerateContent</p>'}
      <p class="hint">统一生成价 ${imageAmount(imageRetailMicros(config.variants[0],model))} / 张，编辑价 ${imageAmount(imageRetailMicros(config.variants[0],model,true))} / 张。尺寸、质量等参数由请求传入；留空使用上游默认。</p>
      ${modelInstructions(model)}${playConversationInfo(config)}
      <div class="bar"><button type="button" class="btn sm ${jsonMode?'':'primary'}" data-act="playImageForm" ${S.playing?'disabled':''}>便捷输入</button><button type="button" class="btn sm ${jsonMode?'primary':''}" data-act="playImageJSON" ${S.playing?'disabled':''}>编辑请求 JSON</button></div>
      ${jsonMode?`${field('请求 JSON',`<textarea class="inp ta mono" rows="12" data-keep="playRequestJSON" spellcheck="false">${h(S.playRequestJSON)}</textarea>`,'填写当前模型的原生请求。模型、账户和渠道由页面选择；参数不会从模型描述自动执行。')}<button type="button" class="btn sm" data-act="copy" data-copy="${h(S.playRequestJSON)}">复制请求 JSON</button>`:
      `${config.editing&&!S.playContinue?field('图片操作',`<select class="sel" data-sel="playImageOperation"><option value="generate" ${editing?'':'selected'}>文字生成</option><option value="edit" ${editing?'selected':''}>参考图 / 图片编辑</option></select>`):''}${config.max_images>1?field('图片张数',`<input class="inp" type="number" min="1" max="${config.max_images}" data-keep="playImageCount" value="${h(S.playImageCount||'1')}">`):''}${editing&&!S.playContinue?playImageInputs(config):''}`}`;
  }
  return `${playConversationInfo(config)}${config.editing&&!S.playContinue?field('图片操作',`<select class="sel" data-sel="playImageOperation" ${S.playing?'disabled':''}><option value="generate" ${editing?'':'selected'}>文字生成</option><option value="edit" ${editing?'selected':''}>参考图 / 图片编辑</option></select>`):''}<div class="fgrid">${field('图片规格',`<select class="sel" data-sel="playImageVariant">${config.variants.map((v,i)=>`<option value="${i}" ${String(i)===String(S.playImageVariant||0)?'selected':''}>${h(imageVariantLabel(v))} · ${imageAmount(imageRetailMicros(v,model,editing))} / 张</option>`).join('')}</select>`)}${field('图片张数',`<select class="sel" data-sel="playImageCount">${Array.from({length:config.max_images},(_,i)=>i+1).map(n=>`<option value="${n}" ${String(n)===String(S.playImageCount||1)?'selected':''}>${n} 张</option>`).join('')}</select>`)}</div><div class="hint">${config.provider==='openai'?(config.responses?'OpenAI Responses':'OpenAI Images'):'Gemini 原生'}文生图，完成后一次返回图片。按所选${editing?'编辑':'生成'}规格预留，按实际返回张数结算。</div>${editing&&!S.playContinue?playImageInputs(config):''}`;
}

function playView(){return '<div class="empty">发送请求后显示响应。</div>';}
function pPlay(){
  const p=S,admin=S.role==='admin',pm=MODELS.find(m=>m.name===p.playModel);
  const routeIds=[...new Set((pm?.routes||[]).flat().map(r=>r.channel_id))];
  const usable=routeIds.map(id=>chan(id)).filter(Boolean);
  const pickedCh=admin&&p.playCh!=='auto'?chan(p.playCh):null;
  const imageMode=p.playMode==='image',imageConfig=pm?.raw.config?.image_generation;
  const reqProto=imageMode?(imageConfig?.provider==='gemini'?'gemini':'images'):p.playProtocol||'chat';
  const reqNative=reqProto==='messages'?'anthropic':reqProto==='gemini'?'gemini':'openai';
  const chNote=!admin
    ? (pm?.available===false?'当前模型没有可用线路':'由服务端自动选择可用线路')
    : pickedCh
    ? `指定渠道：${h(pickedCh.name)}（${PROTO[pickedCh.proto]||pickedCh.proto}${pickedCh.proto!==reqNative?'，将自动进行协议转换':''}${chUsable(pickedCh)?'':' · 当前暂不可用'}）`
    : (usable.length?`路由由服务端在 ${usable.length} 条渠道中自动选择`:'当前模型暂无可用渠道');
  return {t:'调试台',sub:'以当前会话或管理员指定的用户身份调用，执行正常的余额、并发和计费策略。',body:`<div class="split play"><div class="card"><div class="card-b" style="display:grid;gap:12px">
    ${field('用途',`<select class="sel" data-sel="playMode"><option value="text" ${imageMode?'':'selected'}>文本对话</option><option value="image" ${imageMode?'selected':''}>生成图片</option></select>`)}
    ${imageMode?'':field('请求协议',`<select class="sel" data-sel="playProtocol">${[['chat','Chat Completions'],['responses','Responses'],['messages','Anthropic Messages'],['gemini','Gemini']].map(([id,label])=>`<option value="${id}" ${reqProto===id?'selected':''}>${label}</option>`).join('')}</select>`)}
    ${field('模型',`<select class="sel" data-sel="playModel">${MODELS.filter(m=>m.enabled!==false&&Boolean(m.raw.config?.image_generation)===imageMode).map(m=>`<option value="${h(m.name)}" ${m.name===p.playModel?'selected':''}>${h(m.name)}</option>`).join('')}</select>`)}
    ${imageMode?imagePlayOptions(pm):''}
    ${admin?field('渠道',`<select class="sel" data-sel="playCh"><option value="auto">自动（按路由策略）</option>${usable.map(c=>`<option value="${c.id}" ${p.playCh===c.id?'selected':''}>${h(c.name)}（${PROTO[c.proto]||c.proto}）${chUsable(c)?'':' · 暂不可用'}</option>`).join('')}</select>`):''}
    ${admin?clientPicker('play',p.playClient==='auto'?'':p.playClient==='custom'?'custom:'+p.playUA:p.playClient,'自动（沿用模型或渠道配置）'):''}
    ${admin?field('额外请求头',`<textarea class="inp ta" rows="2" data-keep="playHeaders" placeholder="x-session-id: my-session">${h(p.playHeaders)}</textarea>`,'每行一个 Header: Value；支持版本、beta 和会话标识头。'):''}
    <div class="fgrid">${admin?field('以谁的身份',`<select class="sel" data-sel="playUser">${USERS.filter(u=>u.on).map(u=>`<option value="${u.id}" ${u.id===p.playUser?'selected':''}>${h(u.name)} · ${h(u.email)}</option>`).join('')}</select>`,'由所选用户的余额支付'):''}${imageMode?'':field('流式',`<select class="sel" data-sel="playStream"><option value="on" ${p.playStream!=='off'?'selected':''}>流式</option><option value="off" ${p.playStream==='off'?'selected':''}>非流式</option></select>`)}</div>
    ${imageMode?'':field('系统提示词（可选）',`<input class="inp" data-keep="playSys" value="${h(p.playSys)}">`)}
    ${imageMode&&simpleImageConfig(imageConfig)&&p.playRequestMode==='json'?'':field('提示词',`<textarea class="inp ta" rows="4" data-keep="playPrompt">${h(p.playPrompt)}</textarea>`)}
    <div class="play-preview">${chNote}。${admin?'出站代理沿用实际调度渠道的配置。':''}调用结束后显示真实用量与扣费。</div>
    <div style="display:flex;gap:8px"><button class="btn primary" data-act="playRun" ${p.playing||p.playUploading||!p.playModel?'disabled':''}>${busyLbl(p.playing,ic('play',14)+'发送','生成中')}</button>${p.playing?'<button class="btn" data-act="playStop">停止</button>':'<button class="btn" data-act="playClear">清空</button>'}</div>
  </div></div><div class="card" id="play-out">${playView()}</div></div>`};
}

const PAGES = {
  'admin/overview': pOverview, 'admin/logs': pLogs, 'admin/channels': pChannels, 'admin/models': pModels,
  'admin/stats': pStats, 'admin/groups': pGroups, 'admin/guard': pGuard, 'admin/look': pLook, 'admin/proxies': pProxies, 'admin/tasks': pTasks, 'admin/ann': pAnn, 'admin/play': pPlay, 'user/ann': pAnn, 'user/models': pModelsUser, 'admin/errors': pErr, 'user/look': pLook, 'admin/users': pUsers, 'admin/keys': pKeys, 'admin/codes': pCodes, 'admin/settings': pSettings,
  'user/play': pPlay, 'user/usage': pUsage, 'user/keys': pKeys, 'user/logs': pLogs, 'user/wallet': pWallet, 'user/setup': pSetup,
};

/* ---------- 抽屉和弹窗 ---------- */
let fieldSequence = 0;
const field = (label, ctl, hint, cls = '') => {
  const id = 'field-' + (++fieldSequence);
  const control = ctl.replace(/<(input|select|textarea)\b/, '<$1 id="' + id + '"');
  return `<div class="field ${cls}"><label for="${id}">${label}</label>${control}${hint ? `<div class="hint">${hint}</div>` : ''}</div>`;
};
const CH_TABS = new Set(['basic', 'advanced']);
function chAdvancedCount(d) {
  let n = 0;
  if (d.proxy) n++;
  if (d.clientLock) n++;
  if (d.upstreamClient) n++;
  if (String(d.sched?.on) === 'true') n++;
  if (d.guardSel !== 'inherit') n++;
  if (d.limitSel !== 'inherit') n++;
  if (d.autoPruneSel && d.autoPruneSel !== 'inherit') n++;
  if (d.mult !== '' && Number(d.mult) !== 1) n++;
  if (Number(d.maxSessions) > 0) n++;
  if (Number(d.rpmLimit) > 0) n++;
  if (Number(d.dailyLimit) > 0) n++;
  const defWin = D.dollars(D.settings.site?.default_window_limit_micros ?? 80000000);
  if (d.windowLimit !== '' && Number(d.windowLimit) !== Number(defWin)) n++;
  if (d.ttfbTimeout !== '' && d.ttfbTimeout != null) n++;
  if (d.totalTimeout !== '' && d.totalTimeout != null) n++;
  if ((d.tagText || '').trim()) n++;
  if ((d.note || '').trim()) n++;
  if (d.cat && d.cat !== '中转') n++;
  return n;
}
/* ---------- 请求/响应正文对话视图解析（支持 Chat / Responses / Anthropic / Gemini / Images / SSE） ---------- */
function logPrettyVal(v) {
  if (v == null) return '';
  if (typeof v === 'string') {
    const trimmed = v.trim();
    if ((trimmed.startsWith('{') && trimmed.endsWith('}')) || (trimmed.startsWith('[') && trimmed.endsWith(']'))) {
      try { return JSON.stringify(JSON.parse(trimmed), null, 2); } catch (_) { /* keep raw string */ }
    }
    return v;
  }
  try { return JSON.stringify(v, null, 2); } catch (_) { return String(v); }
}
function logExtractText(content) {
  if (content == null) return '';
  if (typeof content === 'string') return content;
  if (Array.isArray(content)) {
    return content.map(p => {
      if (typeof p === 'string') return p;
      if (!p || typeof p !== 'object') return '';
      if (typeof p.text === 'string') return p.text;
      if (p.type === 'image' || p.type === 'image_url' || p.type === 'input_image' || p.inlineData || p.inline_data) return '[图片]';
      return logPrettyVal(p);
    }).filter(Boolean).join('\n');
  }
  if (typeof content === 'object') {
    if (typeof content.text === 'string') return content.text;
    return logPrettyVal(content);
  }
  return String(content);
}
function logParseContentParts(content, out) {
  if (content == null) return;
  if (typeof content === 'string') {
    if (content) out.push({ type: 'text', text: content });
    return;
  }
  if (!Array.isArray(content)) {
    const t = logExtractText(content);
    if (t) out.push({ type: 'text', text: t });
    return;
  }
  for (const part of content) {
    if (typeof part === 'string') {
      if (part) out.push({ type: 'text', text: part });
      continue;
    }
    if (!part || typeof part !== 'object') continue;
    const tp = part.type || '';
    if (tp === 'thinking' || tp === 'reasoning') {
      const t = part.thinking || part.text || (Array.isArray(part.summary) ? part.summary.map(s => s?.text).filter(Boolean).join('\n') : '');
      if (t) out.push({ type: 'thinking', text: t });
    } else if (tp === 'redacted_thinking') {
      out.push({ type: 'thinking', text: '[已省略的加密思考内容]' });
    } else if (tp === 'tool_use') {
      out.push({ type: 'tool_call', id: part.id || '', name: part.name || 'tool', args: part.input });
    } else if (tp === 'tool_result') {
      out.push({ type: 'tool_result', id: part.tool_use_id || '', name: part.name || '', isError: Boolean(part.is_error), content: logExtractText(part.content) });
    } else if (tp === 'image' || tp === 'image_url' || tp === 'input_image' || part.image_url || part.inlineData || part.inline_data) {
      const mime = part.source?.media_type || part.inlineData?.mimeType || part.inline_data?.mime_type || '';
      const url = typeof part.image_url === 'string' ? part.image_url : part.image_url?.url || part.image_url || '';
      const omitted = url === '[image omitted]' || part.source?.data === '[image omitted]' || part.inlineData?.data === '[image omitted]' || part.inline_data?.data === '[image omitted]';
      out.push({ type: 'image', label: `${mime ? mime + ' 图片' : '图片'}${omitted ? '（已脱敏省略）' : ''}` });
    } else if (part.thought === true && typeof part.text === 'string') {
      if (part.text) out.push({ type: 'thinking', text: part.text });
    } else if (part.functionCall || part.function_call) {
      const fc = part.functionCall || part.function_call;
      out.push({ type: 'tool_call', id: fc.id || '', name: fc.name || 'function', args: fc.args });
    } else if (part.functionResponse || part.function_response) {
      const fr = part.functionResponse || part.function_response;
      out.push({ type: 'tool_result', id: fr.id || '', name: fr.name || '', isError: false, content: logPrettyVal(fr.response) });
    } else if (typeof part.text === 'string') {
      if (part.text) out.push({ type: 'text', text: part.text });
    } else if (typeof part.content === 'string') {
      if (part.content) out.push({ type: 'text', text: part.content });
    }
  }
}
function logExtractTools(req) {
  const tools = [];
  if (!req || !Array.isArray(req.tools)) return tools;
  for (const t of req.tools) {
    if (!t || typeof t !== 'object') continue;
    if (t.type === 'function' && t.function && typeof t.function === 'object') {
      tools.push({ name: t.function.name || 'function', desc: t.function.description || '' });
    } else if (Array.isArray(t.functionDeclarations) || Array.isArray(t.function_declarations)) {
      for (const fd of (t.functionDeclarations || t.function_declarations)) {
        if (fd && typeof fd === 'object') tools.push({ name: fd.name || 'function', desc: fd.description || '' });
      }
    } else if (typeof t.name === 'string') {
      tools.push({ name: t.name, desc: t.description || '' });
    } else if (typeof t.type === 'string') {
      tools.push({ name: t.type, desc: t.model ? `model: ${t.model}` : '' });
    }
  }
  return tools;
}
function parseLoggedRequest(req) {
  const out = { params: [], tools: [], messages: [], truncated: false, omitted: false, preview: '' };
  if (!req || typeof req !== 'object') return out;
  if (req.truncated === true && typeof req.omitted === 'string') {
    out.truncated = true;
    out.omitted = true;
    return out;
  }
  if (req.truncated === true && typeof req.preview === 'string') {
    out.truncated = true;
    out.preview = req.preview;
    return out;
  }
  if (req._truncated === true || req.truncated === true) {
    out.truncated = true;
  }
  for (const [k, label] of [['temperature', '温度'], ['top_p', 'top_p'], ['max_tokens', 'max_tokens'], ['max_completion_tokens', 'max_tokens'], ['max_output_tokens', 'max_output'], ['n', '数量'], ['size', '尺寸'], ['quality', '质量'], ['background', '背景']]) {
    if (req[k] != null && req[k] !== '') out.params.push(`${label} ${req[k]}`);
  }
  if (req.reasoning?.effort) out.params.push(`推理 ${req.reasoning.effort}`);
  else if (req.reasoning_effort) out.params.push(`推理 ${req.reasoning_effort}`);
  else if (req.output_config?.effort) out.params.push(`推理 ${req.output_config.effort}`);
  if (req.thinking?.type) out.params.push(`thinking ${req.thinking.type}${req.thinking.budget_tokens ? ' ' + req.thinking.budget_tokens : ''}`);
  if (req.generationConfig) {
    const gc = req.generationConfig;
    if (gc.temperature != null) out.params.push(`温度 ${gc.temperature}`);
    if (gc.maxOutputTokens != null) out.params.push(`max_output ${gc.maxOutputTokens}`);
    const tc = gc.thinkingConfig || gc.thinking_config;
    if (tc?.thinkingLevel || tc?.thinking_level) out.params.push(`推理 ${tc.thinkingLevel || tc.thinking_level}`);
    else if (tc?.thinkingBudget != null || tc?.thinking_budget != null) out.params.push(`thinkingBudget ${tc.thinkingBudget ?? tc.thinking_budget}`);
  }
  out.tools = logExtractTools(req);

  // Anthropic top-level system
  if (req.system != null) {
    const blocks = [];
    logParseContentParts(req.system, blocks);
    if (blocks.length) out.messages.push({ role: 'system', blocks });
  }
  // OpenAI Responses top-level instructions
  if (typeof req.instructions === 'string' && req.instructions.trim()) {
    out.messages.push({ role: 'system', blocks: [{ type: 'text', text: req.instructions }] });
  }
  // Gemini top-level systemInstruction / system_instruction
  const sysInst = req.systemInstruction || req.system_instruction;
  if (sysInst) {
    const blocks = [];
    logParseContentParts(Array.isArray(sysInst.parts) ? sysInst.parts : sysInst, blocks);
    if (blocks.length) out.messages.push({ role: 'system', blocks });
  }

  // OpenAI Chat / Anthropic messages[]
  if (Array.isArray(req.messages)) {
    for (const m of req.messages) {
      if (!m || typeof m !== 'object') continue;
      const rawRole = String(m.role || 'user').toLowerCase();
      const role = rawRole === 'developer' ? 'system' : rawRole === 'model' ? 'assistant' : rawRole;
      const blocks = [];
      if (typeof m.reasoning_content === 'string' && m.reasoning_content) blocks.push({ type: 'thinking', text: m.reasoning_content });
      else if (typeof m.reasoning === 'string' && m.reasoning) blocks.push({ type: 'thinking', text: m.reasoning });
      if (role === 'tool') {
        blocks.push({ type: 'tool_result', id: m.tool_call_id || '', name: m.name || '', isError: false, content: logExtractText(m.content) });
      } else {
        logParseContentParts(m.content, blocks);
      }
      if (Array.isArray(m.tool_calls)) {
        for (const tc of m.tool_calls) {
          if (!tc || typeof tc !== 'object') continue;
          blocks.push({ type: 'tool_call', id: tc.id || '', name: tc.function?.name || tc.name || 'tool', args: tc.function?.arguments ?? tc.arguments });
        }
      }
      if (blocks.length) {
        const effectiveRole = role === 'user' && blocks.every(b => b.type === 'tool_result') ? 'tool' : role;
        out.messages.push({ role: effectiveRole, blocks });
      }
    }
  } else if (req.input !== undefined) {
    // OpenAI Responses input (string or item array)
    if (typeof req.input === 'string') {
      if (req.input) out.messages.push({ role: 'user', blocks: [{ type: 'text', text: req.input }] });
    } else if (Array.isArray(req.input)) {
      for (const item of req.input) {
        if (typeof item === 'string') {
          if (item) out.messages.push({ role: 'user', blocks: [{ type: 'text', text: item }] });
          continue;
        }
        if (!item || typeof item !== 'object') continue;
        if (item.type === 'function_call') {
          out.messages.push({ role: 'assistant', blocks: [{ type: 'tool_call', id: item.call_id || item.id || '', name: item.name || 'function', args: item.arguments }] });
        } else if (item.type === 'function_call_output') {
          out.messages.push({ role: 'tool', blocks: [{ type: 'tool_result', id: item.call_id || '', name: item.name || '', isError: false, content: logExtractText(item.output) }] });
        } else if (item.type === 'reasoning') {
          const t = Array.isArray(item.summary) ? item.summary.map(s => s?.text).filter(Boolean).join('\n') : '';
          out.messages.push({ role: 'assistant', blocks: [{ type: 'thinking', text: t || '[推理摘要已省略]' }] });
        } else if (item.type === 'image_generation_call') {
          out.messages.push({ role: 'assistant', blocks: [{ type: 'tool_call', id: item.id || '', name: 'image_generation', args: item.revised_prompt || item.status || '' }] });
        } else {
          const rawRole = String(item.role || 'user').toLowerCase();
          const role = rawRole === 'developer' ? 'system' : rawRole;
          const blocks = [];
          logParseContentParts(item.content, blocks);
          if (blocks.length) out.messages.push({ role, blocks });
        }
      }
    }
  } else if (Array.isArray(req.contents)) {
    // Gemini generateContent contents[]
    for (const c of req.contents) {
      if (!c || typeof c !== 'object') continue;
      const role = c.role === 'model' ? 'assistant' : 'user';
      const blocks = [];
      logParseContentParts(c.parts, blocks);
      if (blocks.length) {
        const effectiveRole = role === 'user' && blocks.every(b => b.type === 'tool_result') ? 'tool' : role;
        out.messages.push({ role: effectiveRole, blocks });
      }
    }
  } else if (typeof req.prompt === 'string' && req.prompt) {
    // OpenAI Images prompt
    const blocks = [{ type: 'text', text: req.prompt }];
    if (req.image || req.images) blocks.push({ type: 'image', label: '参考图（已脱敏省略）' });
    if (req.mask) blocks.push({ type: 'image', label: '遮罩图（已脱敏省略）' });
    out.messages.push({ role: 'user', blocks });
  }
  return out;
}
function parseResponsesOutputItems(items, blocks) {
  for (const item of items || []) {
    if (!item || typeof item !== 'object') continue;
    if (item.type === 'reasoning') {
      const t = Array.isArray(item.summary) ? item.summary.map(s => s?.text).filter(Boolean).join('\n') : (typeof item.text === 'string' ? item.text : '');
      if (t) blocks.push({ type: 'thinking', text: t });
    } else if (item.type === 'message') {
      logParseContentParts(item.content, blocks);
    } else if (item.type === 'function_call') {
      blocks.push({ type: 'tool_call', id: item.call_id || item.id || '', name: item.name || 'function', args: item.arguments });
    } else if (item.type === 'image_generation_call') {
      blocks.push({ type: 'image', label: `生成图片${item.revised_prompt ? '：' + item.revised_prompt : '（已脱敏省略）'}` });
    } else if (typeof item.text === 'string' && item.text) {
      blocks.push({ type: 'text', text: item.text });
    }
  }
}
function parseLoggedResponse(res) {
  const out = { blocks: [], finishReason: '', truncated: false, omitted: false, preview: '', error: '', isStream: false };
  if (!res || typeof res !== 'object') return out;
  if (res.truncated === true && typeof res.omitted === 'string') {
    out.truncated = true;
    out.omitted = true;
    return out;
  }
  if (res.truncated === true && typeof res.preview === 'string') {
    out.truncated = true;
    out.preview = res.preview;
    return out;
  }
  if (res._truncated === true) {
    out.truncated = true;
  }
  if (res.error) {
    out.error = typeof res.error === 'string' ? res.error : (res.error.message || logPrettyVal(res.error));
    return out;
  }
  // Streaming SSE snapshot { format: "sse", events: [...], truncated: bool }
  if (res.format === 'sse' && Array.isArray(res.events)) {
    out.isStream = true;
    out.truncated = Boolean(res.truncated);
    const events = res.events;
    // Check if OpenAI Responses stream includes final completed/incomplete object
    const finalRespEv = [...events].reverse().find(ev => (ev?.type === 'response.completed' || ev?.type === 'response.incomplete') && Array.isArray(ev?.response?.output));
    if (finalRespEv) {
      parseResponsesOutputItems(finalRespEv.response.output, out.blocks);
      out.finishReason = finalRespEv.response.status || '';
      return out;
    }
    let textBuf = '', thinkBuf = '';
    const chatTools = new Map();
    const anthropicBlocks = new Map();
    const respCalls = new Map();
    const extraBlocks = [];

    for (const ev of events) {
      if (!ev || typeof ev !== 'object') continue;
      if (ev.error) {
        out.error = typeof ev.error === 'string' ? ev.error : (ev.error.message || logPrettyVal(ev.error));
      }
      // OpenAI Chat SSE
      if (Array.isArray(ev.choices) && ev.choices[0]) {
        const ch = ev.choices[0];
        if (ch.finish_reason) out.finishReason = ch.finish_reason;
        const delta = ch.delta || ch.message || {};
        if (typeof delta.reasoning_content === 'string') thinkBuf += delta.reasoning_content;
        else if (typeof delta.reasoning === 'string') thinkBuf += delta.reasoning;
        if (typeof delta.content === 'string') textBuf += delta.content;
        if (Array.isArray(delta.tool_calls)) {
          for (const tc of delta.tool_calls) {
            const idx = tc.index ?? chatTools.size;
            if (!chatTools.has(idx)) chatTools.set(idx, { id: '', name: '', args: '' });
            const cur = chatTools.get(idx);
            if (tc.id) cur.id = tc.id;
            if (tc.function?.name) cur.name += tc.function.name;
            if (typeof tc.function?.arguments === 'string') cur.args += tc.function.arguments;
          }
        }
        continue;
      }
      // Anthropic SSE
      if (ev.type === 'content_block_start' && ev.content_block) {
        const cb = ev.content_block;
        anthropicBlocks.set(ev.index ?? anthropicBlocks.size, {
          type: cb.type === 'tool_use' ? 'tool_call' : cb.type === 'thinking' ? 'thinking' : 'text',
          id: cb.id || '', name: cb.name || '', text: cb.text || cb.thinking || '', args: cb.input && Object.keys(cb.input).length ? JSON.stringify(cb.input) : '',
        });
        continue;
      }
      if (ev.type === 'content_block_delta' && ev.delta) {
        const idx = ev.index ?? 0;
        if (!anthropicBlocks.has(idx)) {
          const dt = ev.delta.type;
          anthropicBlocks.set(idx, { type: dt === 'thinking_delta' ? 'thinking' : dt === 'input_json_delta' ? 'tool_call' : 'text', id: '', name: '', text: '', args: '' });
        }
        const cur = anthropicBlocks.get(idx);
        if (ev.delta.type === 'text_delta' && typeof ev.delta.text === 'string') cur.text += ev.delta.text;
        else if (ev.delta.type === 'thinking_delta' && typeof ev.delta.thinking === 'string') cur.text += ev.delta.thinking;
        else if (ev.delta.type === 'input_json_delta' && typeof ev.delta.partial_json === 'string') cur.args += ev.delta.partial_json;
        continue;
      }
      if (ev.type === 'message_delta' && ev.delta?.stop_reason) {
        out.finishReason = ev.delta.stop_reason;
        continue;
      }
      // OpenAI Responses SSE deltas (when truncated before response.completed)
      if (ev.type === 'response.output_text.delta' && typeof ev.delta === 'string') { textBuf += ev.delta; continue; }
      if ((ev.type === 'response.reasoning_summary_text.delta' || ev.type === 'response.reasoning_text.delta') && typeof ev.delta === 'string') { thinkBuf += ev.delta; continue; }
      if (ev.type === 'response.output_item.added' && ev.item?.type === 'function_call') {
        const key = ev.item.id || String(ev.output_index ?? respCalls.size);
        respCalls.set(key, { id: ev.item.call_id || ev.item.id || '', name: ev.item.name || 'function', args: ev.item.arguments || '' });
        continue;
      }
      if (ev.type === 'response.function_call_arguments.delta' && typeof ev.delta === 'string') {
        const key = ev.item_id || String(ev.output_index ?? 0);
        if (!respCalls.has(key)) respCalls.set(key, { id: key, name: 'function', args: '' });
        respCalls.get(key).args += ev.delta;
        continue;
      }
      if (ev.type === 'response.output_item.done' && ev.item?.type === 'function_call') {
        const key = ev.item.id || String(ev.output_index ?? 0);
        respCalls.set(key, { id: ev.item.call_id || ev.item.id || '', name: ev.item.name || 'function', args: ev.item.arguments || '' });
        continue;
      }
      // Gemini SSE
      if (Array.isArray(ev.candidates) && ev.candidates[0]) {
        const cand = ev.candidates[0];
        if (cand.finishReason) out.finishReason = cand.finishReason;
        for (const part of (cand.content?.parts || [])) {
          if (!part || typeof part !== 'object') continue;
          if (part.thought === true && typeof part.text === 'string') thinkBuf += part.text;
          else if (typeof part.text === 'string') textBuf += part.text;
          else if (part.functionCall || part.function_call) {
            const fc = part.functionCall || part.function_call;
            extraBlocks.push({ type: 'tool_call', id: fc.id || '', name: fc.name || 'function', args: fc.args });
          } else if (part.inlineData || part.inline_data) {
            const mime = part.inlineData?.mimeType || part.inline_data?.mime_type || '图片';
            extraBlocks.push({ type: 'image', label: `${mime}（已脱敏省略）` });
          }
        }
      }
    }
    if (anthropicBlocks.size) {
      for (const [, b] of [...anthropicBlocks.entries()].sort((a, b) => a[0] - b[0])) {
        if (b.type === 'tool_call') out.blocks.push({ type: 'tool_call', id: b.id, name: b.name || 'tool', args: b.args });
        else if (b.text) out.blocks.push({ type: b.type, text: b.text });
      }
    } else {
      if (thinkBuf) out.blocks.push({ type: 'thinking', text: thinkBuf });
      if (textBuf) out.blocks.push({ type: 'text', text: textBuf });
      for (const [, tc] of [...chatTools.entries()].sort((a, b) => a[0] - b[0])) {
        out.blocks.push({ type: 'tool_call', id: tc.id, name: tc.name || 'tool', args: tc.args });
      }
      for (const tc of respCalls.values()) {
        out.blocks.push({ type: 'tool_call', id: tc.id, name: tc.name || 'function', args: tc.args });
      }
      out.blocks.push(...extraBlocks);
    }
    return out;
  }

  // Non-streaming OpenAI Chat JSON
  if (Array.isArray(res.choices) && res.choices[0]) {
    const ch = res.choices[0];
    out.finishReason = ch.finish_reason || '';
    const msg = ch.message || {};
    if (typeof msg.reasoning_content === 'string' && msg.reasoning_content) out.blocks.push({ type: 'thinking', text: msg.reasoning_content });
    else if (typeof msg.reasoning === 'string' && msg.reasoning) out.blocks.push({ type: 'thinking', text: msg.reasoning });
    logParseContentParts(msg.content, out.blocks);
    if (Array.isArray(msg.tool_calls)) {
      for (const tc of msg.tool_calls) {
        if (!tc || typeof tc !== 'object') continue;
        out.blocks.push({ type: 'tool_call', id: tc.id || '', name: tc.function?.name || tc.name || 'tool', args: tc.function?.arguments ?? tc.arguments });
      }
    }
    return out;
  }
  // Non-streaming Anthropic Messages JSON
  if (res.type === 'message' || (res.role === 'assistant' && Array.isArray(res.content))) {
    out.finishReason = res.stop_reason || '';
    logParseContentParts(res.content, out.blocks);
    return out;
  }
  // Non-streaming OpenAI Responses JSON
  if (Array.isArray(res.output)) {
    out.finishReason = res.status || '';
    parseResponsesOutputItems(res.output, out.blocks);
    return out;
  }
  // Non-streaming Gemini JSON
  if (Array.isArray(res.candidates) && res.candidates[0]) {
    const cand = res.candidates[0];
    out.finishReason = cand.finishReason || '';
    logParseContentParts(cand.content?.parts, out.blocks);
    return out;
  }
  // OpenAI Images JSON
  if (Array.isArray(res.data)) {
    res.data.forEach((item, idx) => {
      const note = item?.revised_prompt ? `修订提示词：${item.revised_prompt}` : item?.url ? `返回 URL：${item.url}` : '内嵌图片数据（已脱敏省略）';
      out.blocks.push({ type: 'image', label: `图片 #${idx + 1} · ${note}` });
    });
    return out;
  }
  return out;
}
function renderLogBlock(b) {
  if (b.type === 'thinking') {
    const len = b.text.length;
    const open = len <= 240 ? ' open' : '';
    return `<details class="log-think"${open}><summary>思考过程 <span class="mut small">(${len.toLocaleString('en-US')} 字)</span></summary><div class="log-msg-text">${h(b.text)}</div></details>`;
  }
  if (b.type === 'tool_call') {
    const pretty = logPrettyVal(b.args);
    return `<div class="log-tool call"><div class="log-tool-h"><span class="tag accent">调用工具</span><b class="mono">${h(b.name || 'tool')}</b>${b.id ? `<span class="mut small mono">${h(b.id)}</span>` : ''}</div>${pretty ? `<pre class="log-tool-pre">${h(pretty)}</pre>` : '<div class="mut small">无参数</div>'}</div>`;
  }
  if (b.type === 'tool_result') {
    const pretty = logPrettyVal(b.content);
    const long = pretty.length > 500;
    const body = pretty ? (long ? `<details><summary class="mut small">展开返回结果（${pretty.length.toLocaleString('en-US')} 字）</summary><pre class="log-tool-pre">${h(pretty)}</pre></details>` : `<pre class="log-tool-pre">${h(pretty)}</pre>`) : '<div class="mut small">空返回</div>';
    return `<div class="log-tool result ${b.isError ? 'err' : ''}"><div class="log-tool-h"><span class="tag ${b.isError ? '' : 'line'}">${b.isError ? '工具报错' : '工具返回'}</span>${b.name ? `<b class="mono">${h(b.name)}</b>` : ''}${b.id ? `<span class="mut small mono">${h(b.id)}</span>` : ''}</div>${body}</div>`;
  }
  if (b.type === 'image') {
    return `<div class="log-img-pill">${ic('image', 14)}<span>${h(b.label || '图片')}</span></div>`;
  }
  return `<div class="log-msg-text">${h(b.text || '')}</div>`;
}
function renderLogMsg(msg) {
  const meta = ({
    system: { lbl: '系统提示', cls: 'sys' },
    user: { lbl: '用户', cls: 'usr' },
    assistant: { lbl: '模型回复', cls: 'ast' },
    tool: { lbl: '工具返回', cls: 'tol' },
  })[msg.role] || { lbl: msg.role, cls: 'usr' };
  const totalLen = msg.blocks.reduce((n, b) => n + (b.text?.length || 0), 0);
  const inner = msg.blocks.map(renderLogBlock).join('');
  if (msg.role === 'system' && totalLen > 280) {
    const first = (msg.blocks.find(b => b.text)?.text || '').replace(/\s+/g, ' ').slice(0, 90);
    return `<details class="log-msg ${meta.cls}"><summary class="log-msg-h"><span class="log-role ${meta.cls}">${h(meta.lbl)}</span><span class="mut small log-sys-prev">${h(first)}… (${totalLen.toLocaleString('en-US')} 字，点此展开)</span></summary><div class="log-msg-b">${inner}</div></details>`;
  }
  return `<div class="log-msg ${meta.cls}"><div class="log-msg-h"><span class="log-role ${meta.cls}">${h(meta.lbl)}</span>${msg.badge ? `<span class="tag line mono">${h(msg.badge)}</span>` : ''}</div><div class="log-msg-b">${inner}</div></div>`;
}
function renderLogBodies(L) {
  const req = L.raw.metadata?.request_body, res = L.raw.metadata?.response_body;
  if (!req && !res) return '';
  const view = S.logBodyView === 'json' ? 'json' : 'chat';
  const toggle = `<div class="seg" role="group" aria-label="正文展示方式"><button type="button" class="${view === 'chat' ? 'on' : ''}" data-act="logBodyMode" data-v="chat">对话视图</button><button type="button" class="${view === 'json' ? 'on' : ''}" data-act="logBodyMode" data-v="json">原始 JSON</button></div>`;
  const rawHtml = `
    ${req ? `<div class="log-raw-sec"><div class="log-raw-h"><span class="sub small">保存的请求正文（已脱敏）</span><button type="button" class="btn sm ghost" data-act="copyLogBody" data-id="${h(L.id)}" data-k="request_body">${ic('copy', 13)}复制</button></div><pre class="play-text">${h(JSON.stringify(req, null, 2))}</pre></div>` : ''}
    ${res ? `<div class="log-raw-sec"><div class="log-raw-h"><span class="sub small">保存的响应正文（已脱敏）</span><button type="button" class="btn sm ghost" data-act="copyLogBody" data-id="${h(L.id)}" data-k="response_body">${ic('copy', 13)}复制</button></div><pre class="play-text">${h(JSON.stringify(res, null, 2))}</pre></div>` : ''}`;
  if (view === 'json') {
    return `<div class="sec"><div class="log-body-head"><div class="sec-t" style="margin:0">对话与正文（已脱敏）</div>${toggle}</div><div class="stack" style="margin-top:10px">${rawHtml}</div></div>`;
  }
  const parsedReq = req ? parseLoggedRequest(req) : null;
  const parsedRes = res ? parseLoggedResponse(res) : null;
  const parts = [];
  if (parsedReq?.params?.length) {
    parts.push(`<div class="tags wrap">${parsedReq.params.map(p => `<span class="tag line mono">${h(p)}</span>`).join('')}</div>`);
  }
  if (parsedReq?.tools?.length) {
    parts.push(`<details class="log-tools-decl"><summary><span class="tag line">已声明 ${parsedReq.tools.length} 个工具</span><span class="mut small">${h(parsedReq.tools.slice(0, 6).map(t => t.name).join('、'))}${parsedReq.tools.length > 6 ? ' 等' : ''}</span></summary><div class="log-tools-list">${parsedReq.tools.map(t => `<div class="log-tool-decl-item"><b class="mono">${h(t.name)}</b>${t.desc ? `<span class="sub small">${h(t.desc.slice(0, 180))}${t.desc.length > 180 ? '…' : ''}</span>` : ''}</div>`).join('')}</div></details>`);
  }
  if (parsedReq?.omitted) {
    parts.push(`<div class="note">${ic('info', 15)}<span>该条历史请求正文在旧版 64 KiB 上限时已被省略，无法恢复；新请求已支持完整留存（上限 2 MiB）。</span></div>`);
  } else if (parsedReq?.truncated && parsedReq.preview) {
    parts.push(`<div class="note">${ic('info', 15)}<span>请求正文超过留存上限已截断，以下展示截断预览。</span></div><pre class="play-text">${h(parsedReq.preview)}</pre>`);
  } else {
    if (parsedReq?.truncated) {
      parts.push(`<div class="note">${ic('info', 15)}<span>请求正文超过 2 MiB 保护上限，以下展示已保留的全部内容。</span></div>`);
    }
    if (parsedReq?.messages?.length) {
      parts.push(parsedReq.messages.map(renderLogMsg).join(''));
    }
  }
  if (parsedRes) {
    parts.push(`<div class="log-turn-sep"><span>本次模型响应${parsedRes.isStream ? ' · 流式拼接' : ''}</span>${parsedRes.finishReason ? `<span class="tag line mono">${h(parsedRes.finishReason)}</span>` : ''}</div>`);
    if (parsedRes.omitted) {
      parts.push(`<div class="note">${ic('info', 15)}<span>该条历史响应正文在旧版 64 KiB 上限时已被省略，无法恢复；新请求已支持完整留存（上限 2 MiB）。</span></div>`);
    } else if (parsedRes.truncated && parsedRes.isStream) {
      parts.push(`<div class="note">${ic('info', 15)}<span>该条流式响应已触及快照上限，以下展示已保留的内容（旧日志受原 64 KiB 限制；新请求已合并流式分片并提升至 2 MiB）。</span></div>`);
    } else if (parsedRes.truncated && !parsedRes.preview) {
      parts.push(`<div class="note">${ic('info', 15)}<span>响应正文超过 2 MiB 保护上限，以下展示已保留的全部内容。</span></div>`);
    }
    if (parsedRes.error) {
      parts.push(`<div class="log-msg err"><div class="log-msg-h"><span class="log-role err">上游错误</span></div><div class="log-msg-b"><div class="log-msg-text">${h(parsedRes.error)}</div></div></div>`);
    } else if (parsedRes.truncated && parsedRes.preview) {
      parts.push(`<div class="note">${ic('info', 15)}<span>响应正文超过留存上限已截断，以下展示截断预览。</span></div><pre class="play-text">${h(parsedRes.preview)}</pre>`);
    } else if (parsedRes.blocks.length) {
      parts.push(renderLogMsg({ role: 'assistant', badge: parsedRes.finishReason, blocks: parsedRes.blocks }));
    } else if (!parsedRes.omitted) {
      parts.push(`<div class="mut small">未能从响应体提取标准对话文本，可展开下方原始响应查看。</div>`);
    }
  }
  const rawFold = `<div class="log-raw-folds">
    ${req ? `<details class="log-raw-fold"><summary>保存的请求正文（已脱敏）</summary><pre class="play-text">${h(JSON.stringify(req, null, 2))}</pre></details>` : ''}
    ${res ? `<details class="log-raw-fold"><summary>保存的响应正文（已脱敏）</summary><pre class="play-text">${h(JSON.stringify(res, null, 2))}</pre></details>` : ''}
  </div>`;
  return `<div class="sec"><div class="log-body-head"><div class="sec-t" style="margin:0">对话与内容（已脱敏）</div>${toggle}</div><div class="log-thread">${parts.join('')}${rawFold}</div></div>`;
}
const OV = {
  channel() {
    const d = S.draft, isNew = !d.id, stt = isNew ? 'ok' : chStatus(d);
    const tab = CH_TABS.has(S.ov?.tab) ? S.ov.tab : 'basic';
    const q = S.modelQuery.trim().toLowerCase();
    const cats = [...new Set(CHANNELS.map(c => c.cat))];
    const px = proxyOf(d.proxy), others = px ? CHANNELS.filter(c => c.proxy === px.id && c.id !== d.id).length : 0;
    const routes = d.id ? chRoutes(d.id) : [];
    const byUp = new Map();
    for (const r of routes) {
      if (!byUp.has(r.upstream_model)) byUp.set(r.upstream_model, []);
      byUp.get(r.upstream_model).push(r.model);
    }
    const mf = S.chModelFilter || 'all';
    const availSet = new Set(d.avail);
    const list = d.avail.filter(m => {
      const pubs = byUp.get(m) || [];
      if (q && !m.toLowerCase().includes(q) && !pubs.some(p => p.toLowerCase().includes(q))) return false;
      const bound = pubs.length > 0;
      if (mf === 'bound') return bound;
      if (mf === 'unbound') return !bound;
      return true;
    });
    const extraByUp = new Map();
    for (const r of routes) {
      if (!availSet.has(r.upstream_model)) {
        if (!extraByUp.has(r.upstream_model)) extraByUp.set(r.upstream_model, []);
        extraByUp.get(r.upstream_model).push(r.model);
      }
    }
    const extraRows = [...extraByUp.entries()].filter(([up, pubs]) => {
      if (mf === 'unbound') return false;
      if (q && !up.toLowerCase().includes(q) && !pubs.some(p => p.toLowerCase().includes(q))) return false;
      return true;
    });
    const pubJumpBtns = pubs => `<div class="ch-route-jumps">${[...new Set(pubs)].map(pub => `<button type="button" class="tag mono ch-route-jump" data-act="gotoModel" data-id="${h(pub)}" title="前往「模型与路由」查看 ${h(pub)}">${h(pub)}</button>`).join('')}</div>`;
    const advCount = chAdvancedCount(d);
    const missing = draftTodo(d);
    const basicPanel = `
      <div class="ch-panel" id="channel-panel-basic" role="tabpanel" aria-labelledby="ch-tab-basic">
        ${!isNew && d.reason && stt !== 'ok' && stt !== 'off' ? `<div class="note ch-alert">${chSt(d)}<span>${h(d.reason)}</span></div>` : ''}
        <section class="ch-card">
          <div class="ch-card-h">
            <div class="ch-card-t"><b>1</b><div><h3>连接与并发</h3><p>配置上游协议、地址与共享并发上限</p></div></div>
            ${isNew ? '' : `<button type="button" class="btn sm ghost danger" data-act="chDel" data-id="${d.id}">删除渠道</button>`}
          </div>
          <div class="ch-card-b">
            <div class="fgrid">
              ${field('名称', `<input class="inp" data-bind="name" value="${h(d.name)}" placeholder="例如：某某中转">`)}
              ${field('接口协议', `<select class="sel" data-bind="proto" data-redraw="1">${Object.entries(PROTO).map(([k, v]) => `<option value="${k}" ${k === d.proto ? 'selected' : ''}>${v}</option>`).join('')}</select>`)}
              ${field('Base URL', `<input class="inp mono" data-bind="url" value="${h(d.url)}" placeholder="${d.proto==='gemini'?'https://generativelanguage.googleapis.com':'https://'}">`, d.proto==='gemini'?'Gemini 原生接口：填站点根地址、反代前缀或版本地址（如 /v1beta）；不要填生成方法或 ?key=。密钥通过 x-goog-api-key 发送。':'协议与入站请求一致时原样透传，只替换模型名和密钥。', 'full')}
              ${field('并发上限', `<input class="inp mono" type="number" min="1" max="1000" step="1" data-bind="concurrency" value="${h(d.concurrency)}" inputmode="numeric">`, '渠道内所有密钥共享。默认 3，不代表上游实际额度。')}
              ${field('负载因子', `<input class="inp mono" type="number" min="1" max="100" step="1" data-bind="load" value="${h(d.load)}" inputmode="numeric">`, '默认 1。实际并发上限 = 并发上限 × 负载因子。')}
            </div>
          </div>
        </section>

        <section class="ch-card">
          <div class="ch-card-h">
            <div class="ch-card-t"><b>2</b><div><h3>上游密钥</h3><p>支持多密钥轮询与单独启停，加密保存</p></div></div>
            <span class="tag">${d.keys.length} 把</span>
          </div>
          <div class="ch-card-b">
            <div class="field">
              ${d.keys.length ? `<div class="ch-keylist">${d.keys.map((k, i) => {
                const cooling = isCooling(k.cooldownUntil);
                const status = !k.id ? st('off', '待保存') : !k.enabled ? st('off', '已停用') : cooling ? st('warning', '临时冷却') : st('good', '可用');
                return `<div class="keyrow"><span class="mono ch-key-tail">••••••••${h(k.tail)}</span>${status}${cooling ? `<small class="mut">冷却至 ${h(D.time(k.cooldownUntil))}</small>` : ''}<span class="sp"></span>
                  <div class="keyrow-act">${k.id ? `<button type="button" class="btn sm" data-act="setChKeyEnabled" data-id="${d.id}" data-key-id="${k.id}" data-enabled="${!k.enabled}" title="立即${k.enabled ? '停用' : '启用'}尾号 ${h(k.tail)} 的上游密钥">${k.enabled ? '停用' : '手动恢复'}</button>` : ''}
                  <button type="button" class="btn sm ghost danger" data-act="rmKey" data-i="${i}">移除</button></div></div>`;
              }).join('')}</div>` : ''}
              <div class="ch-inline-add"><input class="inp mono" data-bind="newKey" value="${h(d.newKey || '')}" placeholder="粘贴上游密钥，多个用空格或逗号分隔" aria-label="新的上游密钥"><button type="button" class="btn" data-act="addKey">${ic('plus', 14)}添加</button></div>
              <div class="hint">${d.proto==='gemini'?'填写上游 Gemini API Key，不是本站的用户 Key。':''}加密保存，之后只显示末四位。</div>
            </div>
          </div>
        </section>

        <section class="ch-card">
          <div class="ch-card-h">
            <div class="ch-card-t"><b>3</b><div><h3>已发现模型</h3><p>上游模型发现缓存，不影响既有公开模型路由</p></div></div>
            <span class="tag">共 ${d.avail.length} 个${d.id ? ` · ${routes.length} 条路由` : ''}</span>
          </div>
          <div class="ch-card-b">
            <div class="field">
              <div class="ch-model-tools">
                <button type="button" class="btn sm" data-act="fetchModels" ${d.fetching ? 'disabled' : ''}>${busyLbl(d.fetching, ic('refresh', 14) + '从上游拉取模型', '拉取中')}</button>
                <select class="sel ch-model-filter" data-ch-mfilter="1" aria-label="按上线状态筛选"><option value="all" ${mf === 'all' ? 'selected' : ''}>全部状态</option><option value="unbound" ${mf === 'unbound' ? 'selected' : ''}>未上线</option><option value="bound" ${mf === 'bound' ? 'selected' : ''}>已上线</option></select>
                <input class="inp ch-model-search" data-q="modelQuery" value="${h(S.modelQuery)}" placeholder="筛选已发现模型" aria-label="筛选已发现模型">
              </div>
              <div class="ch-inline-add">
                <input class="inp mono" data-keep="manualModel" value="${h(S.manualModel || '')}" placeholder="也可手动补充上游模型 ID" aria-label="手动补充上游模型 ID">
                <button type="button" class="btn sm" data-act="manualModel">添加到清单</button>
              </div>
              ${!isNew && extraByUp.size ? `<div class="note ch-offline-bar" data-offline-bar="1">${ic('alert', 15)}<span>有 <b>${extraByUp.size}</b> 个已上线模型不在当前上游列表中，可逐条下线或一键剔除。</span><span class="sp"></span><button type="button" class="btn sm danger" data-act="pruneChannelOffline" data-id="${d.id}">一键清理已下线（${extraByUp.size}）</button></div>` : ''}
              <div class="mtable">
                <div class="mh"><span>上游模型 ID</span><span>路由上线状态</span><span></span></div>
                ${(d.avail.length || extraByUp.size) ? ((list.length || extraRows.length) ? list.map(m => {
                  const pubs = byUp.get(m) || [];
                  return `<div class="mrow ${pubs.length ? 'on' : ''}">
                    <span class="mono" title="${h(m)}">${h(m)}${(d.fresh || []).includes(m) ? ' <span class="tag">新</span>' : ''}</span>
                    <span>${pubs.length ? pubJumpBtns(pubs) : '<span class="mut small">未上线</span>'}</span>
                    <div class="ch-mrm ch-mrow-acts">${!isNew && pubs.length ? `<button type="button" class="btn sm ghost danger" data-act="offboardModel" data-id="${d.id}" data-up="${h(m)}" aria-label="从当前渠道下线 ${h(m)}" title="从当前渠道下线并移除路由">下线</button>` : ''}<button type="button" class="btn sm ghost danger" data-act="rmAvailModel" data-v="${h(m)}" aria-label="从清单移除 ${h(m)}" title="从发现清单移除">移除</button></div></div>`;
                }).join('') + extraRows.map(([up, pubs]) => `<div class="mrow on" data-extra-route="1">
                    <span class="ch-up-cell" title="${h(up)}"><span class="mono ch-up-id">${h(up)}</span><span class="tag line">已上线 · 未在发现清单</span></span>
                    <span>${pubJumpBtns(pubs)}</span>
                    <div class="ch-mrm ch-mrow-acts"><button type="button" class="btn sm ghost danger" data-act="offboardModel" data-id="${d.id}" data-up="${h(up)}" aria-label="下线移除 ${h(up)}" title="从当前渠道剔除已下线模型的路由">下线移除</button></div></div>`).join('') : '<div class="empty">没有匹配的模型</div>')
                : `<div class="empty">${d.url.trim() && d.keys.length ? '点上面的「从上游拉取模型」，或直接点底部「保存并上线模型」。' : '先填 Base URL 并添加密钥，然后可拉取上游模型或直接保存并上线。'}</div>`}
              </div>
              <div class="hint">「从上游拉取模型」会以最新上游列表覆盖发现清单；点击「下线 / 下线移除」可直接剔除该渠道上对应的已上线路由（若公开模型无其他可用路由将自动停用）。</div>
            </div>
            <div class="note">${ic('info', 15)}<span>测试连接：读取上游模型列表（${d.proto==='gemini'?'Gemini：默认 GET /v1beta/models；显式版本以地址为准。发现时排除明确不支持 generateContent 的条目，手工 ID 可填 models/ID 或 ID':'OpenAI / Anthropic：GET /v1/models'}），检查地址、代理和一把可用密钥。不会发送聊天请求；若上游不支持列表接口，可在上线模型时手动输入模型 ID。</span></div>
          </div>
        </section>
      </div>`;

    const advancedPanel = `
      <div class="ch-panel" id="channel-advanced" role="tabpanel" aria-labelledby="ch-tab-advanced">
        <section class="ch-card">
          <div class="ch-card-h">
            <div class="ch-card-t"><b>1</b><div><h3>额度、成本与风控保护</h3><p>单独控制渠道会话数、成本倍率、额度阈值与防护开关</p></div></div>
          </div>
          <div class="ch-card-b">
            <div class="fgrid ch-grid-3">
              ${field('最大会话数', `<input class="inp mono" type="number" min="0" max="100000" step="1" data-bind="maxSessions" value="${h(d.maxSessions)}" inputmode="numeric">`, '0 不限')}
              ${field('成本倍率', `<input class="inp mono" data-bind="mult" value="${h(d.mult)}" inputmode="decimal">`, '0 不计成本')}
              ${field('每分钟请求上限', `<input class="inp mono" type="number" min="0" max="100000" step="1" data-bind="rpmLimit" value="${h(d.rpmLimit)}" inputmode="numeric">`, '0 不限')}
              ${field('5 小时花费上限', `<input class="inp mono" data-bind="windowLimit" value="${h(d.windowLimit)}" inputmode="decimal">`, '美元，0 不限')}
              ${field('每日额度', `<input class="inp mono" data-bind="dailyLimit" value="${h(d.dailyLimit)}" inputmode="decimal">`, '美元，0 不限')}
              ${field('客户端要求', `<select class="sel" data-bind="clientLock"><option value="" ${d.clientLock ? '' : 'selected'}>不限客户端</option>${['claude-code', 'codex', 'openai-sdk'].map(id => `<option value="${id}" ${d.clientLock === id ? 'selected' : ''}>只接受 ${clientName(id)}</option>`).join('')}</select>`, '不符合的请求不会走这个渠道')}
            </div>
            <div class="fgrid">
              ${clientPicker('channel',d.upstreamClient||'','跟随请求原客户端（默认透传）')}
            </div>
            <div class="fgrid ch-grid-3">
              ${field('提示词防护', `<select class="sel" data-bind="guardSel"><option value="inherit" ${d.guardSel === 'inherit' ? 'selected' : ''}>跟随全局（现在${GUARD.on ? '开启' : '关闭'}）</option><option value="on" ${d.guardSel === 'on' ? 'selected' : ''}>单独开启</option><option value="off" ${d.guardSel === 'off' ? 'selected' : ''}>单独关闭</option></select>`, '发往上游前检查提示词')}
              ${field('限额保护', `<select class="sel" data-bind="limitSel"><option value="inherit" ${d.limitSel === 'inherit' ? 'selected' : ''}>跟随全局（现在${LIMITG.on ? '开启' : '关闭'}）</option><option value="on" ${d.limitSel === 'on' ? 'selected' : ''}>单独开启</option><option value="off" ${d.limitSel === 'off' ? 'selected' : ''}>单独关闭</option></select>`, `到上限 ${LIMITG.reserve}% 就暂停`)}
              ${field('定时剔除已下线模型', `<select class="sel" data-bind="autoPruneSel"><option value="inherit" ${(d.autoPruneSel || 'inherit') === 'inherit' ? 'selected' : ''}>跟随全局（现在${D.settings.site?.model_refresh_prune ? '开启' : '关闭'}）</option><option value="on" ${d.autoPruneSel === 'on' ? 'selected' : ''}>单独开启</option><option value="off" ${d.autoPruneSel === 'off' ? 'selected' : ''}>单独关闭</option></select>`, '上游隐藏模型未在 /models 返回时可设为单独关闭')}
            </div>
          </div>
        </section>

        <section class="ch-card">
          <div class="ch-card-h">
            <div class="ch-card-t"><b>2</b><div><h3>网络代理、超时与可用时间</h3><p>配置出站代理、响应超时及按时段自动启停</p></div></div>
          </div>
          <div class="ch-card-b">
            <div class="fgrid">
              ${field('出站代理', `<select class="sel" data-bind="proxy" data-redraw="1"><option value="">不使用代理（直连）</option>${PROXIES.map(p => `<option value="${p.id}" ${p.id === d.proxy ? 'selected' : ''}>${h(p.name)} · ${p.type}://${h(p.host)}:${p.port}${p.on ? '' : '（已停用）'}</option>`).join('')}</select>`,
                px ? (px.on ? `${px.latency ? '上次测速 ' + px.latency + ' ms' : '还没测过速'} · ${others ? '另有 ' + others + ' 个渠道在用' : '还没有别的渠道在用'}` : '这个代理已停用，选它的渠道会请求失败') : `在「<a class="lnk" href="#/admin/proxies">代理</a>」里统一维护，这里只选择`, 'full')}
              ${field('首字超时（秒）', `<input class="inp mono" data-bind="ttfbTimeout" value="${h(d.ttfbTimeout || '')}" placeholder="跟随全局（${S.cfg.ttfb}）" inputmode="numeric">`, `超过就换渠道${d.ttfbTimeout ? '' : '，现在按全局 ' + S.cfg.ttfb + ' 秒'}`)}
              ${field('总超时（秒）', `<input class="inp mono" data-bind="totalTimeout" value="${h(d.totalTimeout || '')}" placeholder="跟随全局（${S.cfg.total}）" inputmode="numeric">`, `到点就断开${d.totalTimeout ? '' : '，现在按全局 ' + S.cfg.total + ' 秒'}`)}
              ${field('可用时间', `<select class="sel" data-bind="sched.on" data-redraw="1"><option value="false" ${String(d.sched.on) === 'true' ? '' : 'selected'}>全天可用</option><option value="true" ${String(d.sched.on) === 'true' ? 'selected' : ''}>只在指定时间段可用</option></select>`, '时间段外自动停用，到点启用', String(d.sched.on) === 'true' ? '' : 'full')}
              ${String(d.sched.on) === 'true' ? field('适用日期', `<select class="sel" data-bind="sched.days">${Object.entries(SCHED_DAYS).map(([k, v]) => `<option value="${k}" ${d.sched.days === k ? 'selected' : ''}>${v}</option>`).join('')}</select>`, '其余日期全天停用') + field('时间段', `<div class="ch-time-range"><input class="inp mono" type="time" data-bind="sched.from" value="${h(d.sched.from)}" aria-label="开始时间"><span class="mut">至</span><input class="inp mono" type="time" data-bind="sched.to" value="${h(d.sched.to)}" aria-label="结束时间"></div>`, '结束早于开始表示跨夜', 'full') : ''}
            </div>
          </div>
        </section>

        <section class="ch-card">
          <div class="ch-card-h">
            <div class="ch-card-t"><b>3</b><div><h3>分类与备注</h3><p>用于列表筛选、检索与运维记录</p></div></div>
          </div>
          <div class="ch-card-b">
            <div class="fgrid">
              ${field('渠道类别', `<input class="inp" data-bind="cat" value="${h(d.cat)}" data-list="cats" autocomplete="off" role="combobox" aria-expanded="false" placeholder="官方 / 中转 / 自建"><datalist id="cats">${cats.map(c => `<option value="${h(c)}">`).join('')}</datalist>`, '只用来在列表里筛选和归类')}
              ${field('标签', `<input class="inp" data-bind="tagText" value="${h(d.tagText)}" placeholder="用逗号分隔，例如：便宜, 备用">`)}
              ${field('备注', `<input class="inp" data-bind="note" value="${h(d.note || '')}" placeholder="例如：每月 5 号续费">`, '', 'full')}
            </div>
          </div>
        </section>
      </div>`;

    /* 保存前就告诉用户还差什么，而不是点了保存才报错 */
    return {
      kind: 'drawer wide channel-drawer',
      title: isNew ? '添加渠道' : h(d.name || '渠道'),
      headMeta: isNew
        ? '<span class="tag line">新建</span>'
        : `${chSt(d)}<span class="tag line">${h(PROTO[d.proto] || d.proto)}</span>`,
      subhead: `<div class="ch-tabs" role="tablist" aria-label="渠道配置分区">
        <button type="button" id="ch-tab-basic" class="ch-tab ${tab === 'basic' ? 'on' : ''}" role="tab" aria-selected="${tab === 'basic'}" aria-controls="channel-panel-basic" data-act="chTab" data-tab="basic">${ic('server', 15)}<span>基本配置</span></button>
        <button type="button" id="ch-tab-advanced" class="ch-tab ${tab === 'advanced' ? 'on' : ''}" role="tab" aria-selected="${tab === 'advanced'}" aria-controls="channel-advanced" data-act="openChAdvanced" data-tab="advanced">${ic('sliders', 15)}<span>高级设置</span>${advCount ? `<span class="ch-tab-badge" aria-label="已自定义 ${advCount} 项">${advCount}</span>` : ''}</button>
      </div>`,
      body: `<div class="ov-b pad channel-form">${tab === 'advanced' ? advancedPanel : basicPanel}</div>`,
      foot: `<div class="ch-foot-left">
          <button type="button" class="btn" data-act="testDraft" ${d.testing ? 'disabled' : ''}>${busyLbl(d.testing, ic('zap') + '测试连接', '测试中')}</button>
          <span class="mut small ch-todo" id="ov-todo">${missing}</span>
        </div>
        <div class="ch-foot-right">
          <button type="button" class="btn" data-act="closeOv">取消</button>
          <button type="button" class="btn" data-act="saveChOnboard">${isNew ? '保存并上线模型' : '保存并上线'}</button>
          <button type="button" class="btn primary" data-act="saveCh">${isNew ? '添加渠道' : '保存'}</button>
        </div>`,
    };
  },
  log(o) {
    const L = LOGS.find(l => l.id === o.id), admin = S.role === 'admin', m = MODELS.find(x => x.name === L.model);
    const list = L.list ?? 0, tk = { tin: L.tin, tout: L.tout, tcache: L.tcache, tcw: L.tcw || 0 };
    const usage = [['输入', L.tin, L.prices?.[0] || 0], ['输出', L.tout, L.prices?.[1] || 0], ['缓存读取', L.tcache, L.prices?.[2] || 0], ['缓存写入', L.tcw || 0, L.prices?.[3] || 0]].filter(r => r[1]);
    const kv = (k, v) => `<div><span class="sub small">${k}</span><b>${v}</b></div>`;
    return {
      kind: 'drawer wide', title: '请求详情',
      body: `<div class="ov-b">
        <div class="sec"><div style="display:flex;align-items:center;gap:12px;flex-wrap:wrap">
          <div>${logSt(L)}${L.err ? `<div class="sub small" style="margin-top:2px">${h(L.err)}</div>` : ''}</div>
          <span class="sp"></span>
          <span class="mut small">${ymd(L.t)} ${hms(L.t)} · 请求 ID <span class="mono">${L.id}</span></span>
          <button class="btn sm ghost" data-act="copy" data-copy="${L.id}">${ic('copy', 14)}复制 ID</button></div></div>

        ${L.kind === 'fail' ? (x => `<div class="sec"><div class="sec-t">报错信息</div><dl class="dl" style="grid-template-columns:104px minmax(0,1fr)">${admin && (L.raw.error_code || L.raw.metadata?.upstream_status) ? `<dt>错误码</dt><dd class="mono small">${h(L.raw.error_code || '—')}${L.raw.metadata?.upstream_status ? ` · 上游 HTTP ${h(String(L.raw.metadata.upstream_status))}` : ''}</dd>` : ''}${admin ? `<dt>上游原始报错</dt><dd class="mono small" style="white-space:pre-wrap;overflow-wrap:anywhere">${h(errRaw(L))}</dd>` : ''}<dt>返回给客户端</dt><dd>${h(x.text)}</dd>${admin ? `<dt>命中规则</dt><dd class="sub">${x.rule ? h(x.rule.name) : '未命中定制规则'}${x.hidden ? '，抹掉了 ' + x.hidden + ' 处地址或内部标识' : ''}　<a class="lnk" href="#/admin/errors">改规则</a></dd>` : ''}</dl></div>`)(rewriteErr(L.code, L.err, L.id, L)) : ''}
        <div class="sec"><div class="sec-t">请求</div><div class="mgrid">
          ${admin ? kv('用户', h(L.user)) : kv('密钥', h(L.key))}
          ${kv('模型', `<span class="mono">${h(L.model)}</span><div class="mut small">${h(L.group || 'default')} · ×${L.rate}</div>`)}
          ${kv('推理级别', L.reasoningEffort ? `<span class="tag line mono">${h(L.reasoningEffort)}</span>` : '<span class="mut">未指定</span>')}
          ${kv('入站协议', h(L.proto))}${kv('响应方式', streamLabel(L.stream))}
          ${kv('客户端', `${h(logClient(L))}${L.ua && L.ua !== logClient(L) ? `<div class="mut small mono">${h(L.ua)}</div>` : ''}`)}
          ${kv('来源 IP', `${h(L.ip) || '未记录'}${L.ip ? `<div class="mut small">${h(logRegion(L))}${L.region ? '（大致位置）' : ''}</div>` : ''}<div class="mut small">访问本站的客户端 IP；上游出口由渠道代理及其分流规则决定。</div>`)}
          ${L.raw.error_code==='client_disconnected'?kv('客户端断开','是'):''}
          ${kv('防破限', L.guard ? `<span class="warn-text">命中「${h(L.guard)}」，${L.guardAction==='block'?'已拦截':'仅记录'}</span>` : '未命中')}
          ${kv('并发占用', L.conc + ' 路')}
          ${kv('排队时间', L.queue ? L.queue + ' ms' : '未排队')}
          ${L.inBytes!=null||L.outBytes!=null?kv('请求体 / 响应体',tok(L.inBytes)+' / '+tok(L.outBytes)):''}
          ${kv('usage 来源', `<span class="${L.usageSourceCode === 'upstream' ? '' : 'warn-text'}">${h(L.usageSrc)}</span>`)}
        </div></div>

        ${L.status==='uncertain'?settlementPanel(L,admin):''}
        <div class="sec"><div class="sec-t">性能</div><div class="mgrid">
          ${kv('首字延迟', dur(L.ttfb))}${kv('总耗时', dur(L.total))}
          ${kv('首字后的生成耗时', L.total > L.ttfb ? dur(L.total - L.ttfb) : '—')}
          ${kv('输出速度', fmtTps(L.tps))}
          ${L.image?kv('生成图片',L.images+' 张'):kv('计费 token', tokAll(tk).toLocaleString('en-US'))}
          ${kv('缓存命中率', L.cacheHit ? L.cacheHit.toFixed(1) + '%' : '未命中')}
          ${kv('推理 token', L.treason ? L.treason.toLocaleString('en-US') + '（已含在输出里）' : '无')}
          ${admin ? kv('重试次数', Math.max(0, L.attempts.length - 1) + ' 次') : ''}
          ${admin ? kv('上游请求 ID', `<span class="mono">${h(L.upId)}</span>`) : ''}
        </div></div>

        ${admin ? `<div class="sec"><div class="sec-t">上游尝试</div>${L.attempts.length ? `<div class="steps">${L.attempts.map((a, i) => {
          const up = a.upstream_model || modelRouteOf(L.model, a.ch)?.upstream_model || L.model;
          return `<div class="step"><span class="n">${i + 1}</span><div class="cell2"><b>${h(chName(a.ch))}</b><small>密钥 ••••${h(a.key)} · 上游模型 <span class="mono">${h(up)}</span></small><small>${a.code === 200 ? st('good', '200 成功') : st('critical', a.code + ' ' + a.reason)}</small></div><span class="mono mut">${dur(a.ms / 1000)}</span></div>`;
        }).join('')}</div>` : '<p class="sub">请求在网关就被拒绝，没有发往任何上游。</p>'}</div>`
        : L.attempts.length > 1 ? `<div class="sec"><div class="note">${ic('info')}<span>${L.kind === 'retried' ? `第一条线路出了问题，系统自动换线路后成功，多等了约 ${dur(L.attempts[0].ms / 1000)}。` : '所有可用线路都失败了，这次请求没有扣费。'}</span></div></div>` : ''}

        ${admin ? renderLogBodies(L) : ''}<div class="sec"><div class="sec-t">用量与花费</div>${L.image?imageLogUsage(L,admin):usage.length ? `<table class="tbl"><thead><tr><th>项目</th><th class="num">Token</th><th class="num">单价 / 百万</th><th class="num">金额</th></tr></thead><tbody>
          ${usage.map(r => `<tr><td>${r[0]}</td><td class="num">${r[1].toLocaleString('en-US')}</td><td class="num">${money(r[2])}</td><td class="num">${cost4(r[1] * r[2] / 1e6)}</td></tr>`).join('')}
          <tr><td>模型分组倍率（${h(L.group || 'default')}）</td><td></td><td class="num">×${L.rate}</td><td class="num">${cost4(list)} → ${cost4(L.cost)}</td></tr>
          <tr><td><b>${admin ? '向用户扣费' : '扣费'}</b></td><td class="num"><b>${tokAll(tk).toLocaleString('en-US')}</b></td><td></td><td class="num"><b>${cost4(L.cost)}</b></td></tr>
          ${admin ? `<tr><td>上游成本</td><td></td><td></td><td class="num">${cost4(L.up)}</td></tr><tr><td>毛利</td><td></td><td></td><td class="num">${cost4(L.cost - L.up)}</td></tr>` : ''}</tbody></table>` : `<p class="sub">${L.status==='uncertain'||L.cost?`本次实际扣费 $${L.cost.toFixed(6)}，未提供精确的 token 明细。`:'没有产生可计费用量。'}</p>`}</div>
        <div class="sec"><div class="note">${ic('info')}<span>${admin && (L.raw.metadata?.request_body || L.raw.metadata?.response_body) ? '以上请求与响应正文已做基础脱敏留存；如需关闭，可在「设置 → 日志与隐私」中调整。' : `没有保存这次请求的提示词和回复内容${admin ? '；需要排查时可以在「设置 → 日志与隐私」里临时打开正文留存' : ''}。`} IP 和客户端信息只用于排查和限流。</span></div></div>
      </div>`,
    };
  },
  topup(o) {
    const u = USERS.find(x => x.id === o.id);
    return {
      kind: 'modal', title: `给 ${h(u.name)} 充值`,
      body: `<form class="ov-b pad" data-form="topupDo" id="ovf"><p class="sub">当前余额 ${money(u.balance)}。填负数可以扣减。</p>${field('金额（美元）', '<input class="inp mono" name="amt" value="20" inputmode="decimal" autofocus>')}${field('备注', '<input class="inp" name="note" placeholder="例如：十一月预付">', '会出现在对方的入账记录里')}</form>`,
      foot: '<button class="btn" data-act="closeOv">取消</button><button class="btn primary" form="ovf">确认充值</button>',
    };
  },
  newCode() {
    return {
      kind: 'modal', title: '生成兑换码',
      body: `<form class="ov-b pad" data-form="codeDo" id="ovf"><div class="fgrid">${field('面额（美元）', '<input class="inp mono" name="amt" value="20" inputmode="decimal" autofocus>')}${field('数量', '<input class="inp mono" name="n" value="3" inputmode="numeric">', '一次最多 20 个')}</div>${field('有效期', '<select class="sel" name="exp"><option value="30">30 天</option><option value="90">90 天</option></select>')}</form>`,
      foot: '<button class="btn" data-act="closeOv">取消</button><button class="btn primary" form="ovf">生成</button>',
    };
  },
  proxy(o) {
    const p = o.id === 'new' ? { id: null, name: '', type: 'socks5', host: '127.0.0.1', port: '', user: '', pass: '', note: '', on: true, latency: 0 } : proxyOf(o.id);
    const used = o.id === 'new' ? 0 : proxyUse(p.id);
    return {
      kind: 'modal', title: o.id === 'new' ? '添加代理' : '编辑代理',
      body: `<form class="ov-b pad" data-form="proxyDo" id="ovf">
        ${field('名称', `<input class="inp" name="name" value="${h(p.name)}" placeholder="例如：香港 1 号" autofocus>`)}
        <div class="fgrid">${field('类型', `<select class="sel" name="type"><option value="socks5" ${p.type === 'socks5' ? 'selected' : ''}>SOCKS5</option><option value="http" ${p.type === 'http' ? 'selected' : ''}>HTTP</option></select>`)}
        ${field('备注', `<input class="inp" name="note" value="${h(p.note)}" placeholder="线路、用途">`)}
        ${field('主机', `<input class="inp mono" name="host" value="${h(p.host)}" placeholder="127.0.0.1 或域名">`)}${field('端口', `<input class="inp mono" name="port" value="${h(p.port)}" inputmode="numeric" placeholder="1080">`)}
        ${field('用户名', `<input class="inp mono" name="user" value="${h(p.user)}" placeholder="留空表示免认证">`)}${field('密码', `<input class="inp mono" name="pass" type="password" value="${h(p.pass)}">`)}</div>
        ${used ? `<div class="note">${ic('info')}<span>目前有 ${used} 个渠道在用这个代理，改完对它们一起生效。</span></div>` : ''}
      </form>`,
      foot: '<button class="btn" data-act="closeOv">取消</button><button class="btn primary" form="ovf">保存</button>',
    };
  },
  group(o) {
    const isNew = o.id === 'new', g = isNew ? { name: '', rate: 1, note: '' } : GROUPS.find(x => x.name === o.id);
    return {
      kind: 'modal', title: isNew ? '添加分组' : '编辑分组',
      body: `<form class="ov-b pad" data-form="groupDo" id="ovf">
        <div class="fgrid">${field('名称', `<input class="inp" name="name" value="${h(g.name)}" placeholder="例如：Claude 系列" autofocus>`)}${field('倍率', `<input class="inp mono" name="rate" value="${g.rate}" inputmode="decimal">`, '1 按标价，0.9 九折，0 不计费')}</div>
        ${field('说明', `<input class="inp" name="note" value="${h(g.note)}" placeholder="可选">`)}
        <div class="field"><span class="flabel">这个分组里的模型</span>
          <div class="mtable" style="max-height:230px;margin-top:0">${MODELS.map(m => {
            const mine = !isNew && m.group === g.name;
            return `<div class="mrow on" style="grid-template-columns:minmax(0,1fr) auto"><label><input type="checkbox" name="m" value="${h(m.name)}" ${mine ? 'checked' : ''}><span class="mono">${h(m.name)}</span></label><span class="mut small">${mine ? '' : '现在在「' + h(groupOf(m).name) + '」'}</span></div>`;
          }).join('')}</div>
          <div class="hint">一个模型只能属于一个分组，勾选后会从原来的分组移过来。</div></div>
      </form>`,
      foot: '<button class="btn" data-act="closeOv">取消</button><button class="btn primary" form="ovf">保存</button>',
    };
  },
  rule(o) {
    const isNew = o.id === 'new', r = isNew ? { name: '', mode: 'keyword', words: '', scope: [], action: 'inherit' } : GUARD_RULES.find(x => x.id === o.id);
    return {
      kind: 'modal', title: isNew ? '添加规则' : '编辑规则',
      body: `<form class="ov-b pad" data-form="ruleDo" id="ovf">
        ${field('名称', `<input class="inp" name="name" value="${h(r.name)}" placeholder="例如：代写与代考" autofocus>`)}
        <div class="fgrid">${field('匹配方式', `<select class="sel" name="mode"><option value="keyword" ${r.mode === 'keyword' ? 'selected' : ''}>关键词</option><option value="regex" ${r.mode === 'regex' ? 'selected' : ''}>正则表达式</option></select>`)}
        ${field('命中后', `<select class="sel" name="action"><option value="inherit" ${r.action === 'inherit' ? 'selected' : ''}>跟随全局（现在是${GUARD.action === 'block' ? '拦截' : '仅记录'}）</option><option value="block" ${r.action === 'block' ? 'selected' : ''}>拦截</option><option value="log" ${r.action === 'log' ? 'selected' : ''}>仅记录</option></select>`)}</div>
        <div class="field"><label>内容</label><textarea class="inp ta mono" name="words" rows="3" placeholder="关键词用逗号或换行分开；正则每行一条">${h(r.words)}</textarea><div class="hint">关键词命中任意一个就算；正则不区分大小写。</div></div>
        <div class="field"><span class="flabel">只对这些渠道生效（一个都不勾表示全部渠道）</span>
          <div class="tags wrap" style="max-width:none">${CHANNELS.map(c => `<label class="tag pick"><input type="checkbox" name="ch" value="${c.id}" ${r.scope.includes(c.id) ? 'checked' : ''}>${h(c.name)}</label>`).join('')}</div></div>
        <div class="field"><label>试一下（不会保存，也不会发出去）</label>
          <div style="display:flex;gap:8px"><input class="inp" name="sample" placeholder="粘贴一段提示词，看这条规则会不会命中"><button type="button" class="btn" data-act="ruleTest">测试</button></div>
          <div id="rule-test" class="hint" aria-live="polite"></div></div>
      </form>`,
      foot: '<button class="btn" data-act="closeOv">取消</button><button class="btn primary" form="ovf">保存</button>',
    };
  },
  err(o) {
    const isNew = o.id === 'new', r = isNew ? { name: '', mode: 'status', kind: '状态码', match: '', reply: '', keepId: true } : ERR_RULES.find(x => x.id === o.id);
    const mode = r.mode || ({ '状态码': 'status', '关键词': 'keyword', '正则': 'regex' })[r.kind] || 'status';
    return {
      kind: 'modal', title: isNew ? '添加改写规则' : '编辑改写规则',
      body: `<form class="ov-b pad" data-form="errDo" id="ovf">
        ${field('名称', `<input class="inp" name="name" value="${h(r.name)}" placeholder="例如：上游限流" autofocus>`)}
        <div class="fgrid">${field('匹配方式', `<select class="sel" name="kind">${[['status', '状态码'], ['keyword', '关键词'], ['regex', '正则']].map(([k, lbl]) => `<option value="${k}" ${mode === k ? 'selected' : ''}>${lbl}</option>`).join('')}</select>`, '状态码最先匹配')}
        ${field('匹配内容', `<input class="inp mono" name="match" value="${h(r.match)}" placeholder="429,503">`, '多个用逗号分开；正则只写一条')}</div>
        <div class="field"><label>返回给客户端的内容</label><textarea class="inp ta" name="reply" rows="3" placeholder="例如：当前请求较多，请稍后重试。">${h(r.reply)}</textarea><div class="hint">不要写上游的名字和地址。</div></div>
        ${field('附上请求 ID', `<select class="sel" name="keepId"><option value="yes" ${r.keepId ? 'selected' : ''}>附上，方便用户找你排查</option><option value="no" ${r.keepId ? '' : 'selected'}>不附</option></select>`)}
      </form>`,
      foot: '<button class="btn" data-act="closeOv">取消</button><button class="btn primary" form="ovf">保存</button>',
    };
  },
  confirm(o) {
    return { kind: 'modal', title: h(o.title), body: `<div class="ov-b pad"><p class="sub">${h(o.text)}</p></div>`, foot: `<button class="btn" data-act="closeOv" ${o.busy ? 'disabled' : ''}>取消</button><button class="btn primary" data-act="confirmDo" ${o.busy ? 'disabled' : ''}>${busyLbl(o.busy, h(o.yes), '处理中')}</button>` };
  },
  onboard() {
    const ob = S.onboard;
    if (!ob) return { kind: 'modal xl', title: '从渠道批量上线模型', body: '<div class="ov-b pad"><div class="empty">请先选择一个渠道</div></div>', foot: '<button class="btn" data-act="closeOv">关闭</button>' };
    const c = chan(ob.channelId);
    const rows = onboardFilteredRows(ob);
    const picked = (ob.rows || []).filter(r => r.checked);
    const offlineRows = (ob.rows || []).filter(r => r.offline && r.alreadyBound);
    const missingPrice = picked.filter(onboardMissingPrice);
    const flt = ob.filter || 'all';
    return {
      kind: 'modal xl onboard-modal',
      title: c ? `从「${h(c.name)}」批量上线模型` : '从渠道批量上线模型',
      body: `<div class="ov-b pad stack">
        <div class="bar ob-bar" style="margin:0">
          ${CHANNELS.length ? `<select class="sel ob-ch-sel" data-ob-ch="1" aria-label="选择渠道">${CHANNELS.map(x => `<option value="${x.id}" ${x.id === ob.channelId ? 'selected' : ''}>${h(x.name)}（${PROTO[x.proto]}）</option>`).join('')}</select>` : ''}
          <button type="button" class="btn sm" data-act="obFetch" ${ob.fetching ? 'disabled' : ''}>${busyLbl(ob.fetching, ic('refresh', 14) + '刷新上游模型', '拉取中')}</button>
          ${offlineRows.length ? `<button type="button" class="btn sm danger" data-act="pruneChannelOffline" data-id="${h(ob.channelId)}">清理已下线（${offlineRows.length}）</button>` : ''}
          <select class="sel ob-flt-sel" data-ob-flt="1" aria-label="按模型状态筛选">
            <option value="all" ${flt === 'all' ? 'selected' : ''}>全部模型</option>
            <option value="unbound" ${flt === 'unbound' ? 'selected' : ''}>仅未上线</option>
            <option value="bound" ${flt === 'bound' ? 'selected' : ''}>已上线</option>
            <option value="missing" ${flt === 'missing' ? 'selected' : ''}>缺少标价</option>
          </select>
          <button type="button" class="btn sm" data-act="obAll" data-v="new">仅选未上线</button>
          <button type="button" class="btn sm" data-act="obAll" data-v="on">全选</button>
          <button type="button" class="btn sm" data-act="obAll" data-v="off">全不选</button>
          <span class="sp"></span>
          <input class="inp ob-search" data-ob-q="1" value="${h(ob.query || '')}" placeholder="筛选模型名" aria-label="筛选模型名">
        </div>
        <div class="bar ob-bar" style="margin:0">
          <input class="inp mono ob-manual" data-ob-manual="1" value="${h(ob.manual || '')}" placeholder="手工添加上游模型 ID（上游不支持 /models 时可用）" aria-label="手工添加上游模型 ID">
          <button type="button" class="btn sm" data-act="obManual">添加到列表</button>
          <span class="sp"></span>
          <label class="mut small ob-group-lbl">新建模型默认定价分组
            <select class="sel ob-group-sel" data-ob-defgroup="1">${GROUPS.map(g => `<option value="${g.id}" ${g.id === ob.defaultGroupId ? 'selected' : ''}>${h(g.name)} ×${g.rate}</option>`).join('')}</select>
          </label>
        </div>
        <div class="bar ob-batch-bar" style="margin:0">
          <span class="mut small">批量设置（已勾选的新建模型）：</span>
          <button type="button" class="btn sm" data-act="obBatchFree">所选新建设为免费</button>
          ${['openai','gemini'].includes(c?.proto)?`<button type="button" class="btn sm" data-act="obImagePurpose">所选新模型设为生图</button><span class="ob-batch-group"><input class="inp mono ob-batch-price" data-ob-batch-img-price="1" value="${h(ob.batchImagePrice || '')}" inputmode="decimal" placeholder="生图单价 $" aria-label="批量生图单价"><button type="button" class="btn sm" data-act="obBatchImagePrice">填入所选生图</button></span>`:''}
        </div>
        <div class="tbl-wrap ob-tbl-wrap"><table class="tbl ob-tbl">
          <thead><tr>
            <th class="ck"><input type="checkbox" class="chk" data-act="obAllToggle" ${rows.length && rows.every(r => r.checked) ? 'checked' : ''} aria-label="全选当前列表"></th>
            <th>上游模型 ID</th><th>对外公开名</th><th>上线方式</th><th>用途与标价</th><th>权重</th><th>优先级</th>
          </tr></thead>
          <tbody id="ob-tbody">${onboardRowsHtml(ob, c, rows)}</tbody>
        </table></div>
        <datalist id="public-model-options">${MODELS.map(m => `<option value="${h(m.name)}">`).join('')}</datalist>
        <div class="hint">新建生图模型可选择「生图（美元 / 张）」并填写每张价格，生成与编辑默认同价；挂载已有模型保留其用途和价格。新建文本模型将自动从内置价格表预填标价，并按「设置 → 模型默认能力」自动勾选能力（当前默认：${D.defaultModelCapabilities().map(k => (MODEL_CAP_LIST.find(([id]) => id === k) || [, k])[1]).join('、') || '无'}）；未匹配到的模型请填写输入/输出标价或勾选「免费」。若公开模型已存在，建议选「挂载到已有模型」把当前渠道追加进它的路由。</div>
      </div>`,
      foot: `<span class="sp"><span class="mut small" id="ob-foot-hint">已选 ${picked.length} 项${missingPrice.length ? ` · 还有 ${missingPrice.length} 项新建模型需填标价或勾选免费` : ''}</span></span>
        <button type="button" class="btn" data-act="closeOv">取消</button>
        <button type="button" class="btn primary" data-act="obSubmit" ${ob.submitting || !picked.length ? 'disabled' : ''}>${busyLbl(ob.submitting, `上线所选（${picked.length}）`, '上线中')}</button>`,
    };
  },
  };
function onboardMissingPrice(r){return r.mode==='create'&&!r.free&&!(r.purpose==='image'?Number(r.imagePrice)>0:Number(r.input)>0||Number(r.output)>0);}
function onboardFilteredRows(ob) {
  const q = (ob.query || '').trim().toLowerCase(), flt = ob.filter || 'all';
  return (ob.rows || []).filter(r => {
    if (q && !r.upstream.toLowerCase().includes(q) && !r.publicName.toLowerCase().includes(q)) return false;
    if (flt === 'unbound') return !r.alreadyBound;
    if (flt === 'bound') return !!r.alreadyBound;
    if (flt === 'missing') return onboardMissingPrice(r);
    return true;
  });
}
function onboardRowsHtml(ob, c, rows = onboardFilteredRows(ob)) {
  if (!rows.length) {
    return `<tr><td colspan="7"><div class="empty">${c ? ((ob.rows || []).length ? '当前筛选条件下没有匹配的模型。' : '当前渠道还没有已发现模型。点击「刷新上游模型」或上方手工添加模型 ID。') : '请先创建并选择渠道。'}</div></td></tr>`;
  }
  return rows.map(r => {
    const i = ob.rows.indexOf(r);
    const existing = MODELS.find(m => m.name === r.publicName.trim());
    const needPrice = r.checked && onboardMissingPrice(r);
    return `<tr class="${needPrice ? 'ob-miss' : ''}">
      <td class="ck"><input type="checkbox" class="chk" data-ob="${i}.checked" ${r.checked ? 'checked' : ''} aria-label="选择 ${h(r.upstream)}"></td>
      <td class="cell2"><div class="ob-up-row"><b class="mono" title="${h(r.upstream)}">${h(r.upstream)}</b>${r.offline ? '<span class="tag line">上游已下线</span>' : ''}</div><div class="ob-up-sub"><small>${r.offline ? '已不在上游列表，但仍绑定路由' : r.alreadyBound ? '当前渠道已挂载路由' : r.ambiguous ? '多个公开名使用此 ID，请选择' : r.mode==='attach'?'已有同模型，沿用定价并分流':'尚未挂载到当前渠道'}</small>${r.alreadyBound ? `<button type="button" class="btn sm ghost danger ob-off-act" data-act="offboardModel" data-id="${h(ob.channelId)}" data-up="${h(r.upstream)}">${r.offline ? '下线移除' : '下线'}</button>` : ''}</div></td>
      <td><input class="inp mono" data-ob="${i}.publicName" value="${h(r.publicName)}" data-list="public-model-options" autocomplete="off" role="combobox" aria-expanded="false" aria-label="对外公开名"></td>
      <td><select class="sel" data-ob="${i}.mode" aria-label="上线方式">
        <option value="create" ${r.mode === 'create' ? 'selected' : ''}>新建公开模型</option>
        <option value="attach" ${r.mode === 'attach' ? 'selected' : ''}>${existing ? '挂载到已有模型' : '挂载（需先选已有模型）'}</option>
      </select></td>
      <td>${r.mode === 'attach'
        ? `<span class="mut small">${existing ? `沿用「${h(existing.name)}」标价` : '请填已有模型名或改用新建'}</span>`
        : `${['openai','gemini'].includes(c?.proto)?`<select class="sel" data-ob="${i}.purpose" aria-label="模型计价用途"><option value="text" ${r.purpose==='image'?'':'selected'}>文本（美元 / 百万 token）</option><option value="image" ${r.purpose==='image'?'selected':''}>生图（美元 / 张，参数透传）</option></select>`:''}<div class="ob-price-cell">
            ${r.purpose==='image'?`<input class="inp mono" data-ob="${i}.imagePrice" value="${h(r.imagePrice||'')}" inputmode="decimal" placeholder="每张价格" aria-label="每张图片标价" ${r.free?'disabled':''}>`:`<input class="inp mono" data-ob="${i}.input" value="${h(r.input)}" inputmode="decimal" placeholder="输入" aria-label="输入标价" ${r.free ? 'disabled' : ''}>
            <span class="mut">/</span>
            <input class="inp mono" data-ob="${i}.output" value="${h(r.output)}" inputmode="decimal" placeholder="输出" aria-label="输出标价" ${r.free ? 'disabled' : ''}>`}
            <label class="tag pick" title="勾选表示免费模型"><input type="checkbox" data-ob="${i}.free" ${r.free ? 'checked' : ''}>免费</label>
          </div><div class="mut small" data-ob-price-note>${r.purpose==='image'?'生成/编辑同价；无需逐规格配置':r.matched?'已匹配价格表':''}</div>`}</td>
      <td><input class="inp mono ob-w-inp" type="number" min="1" max="100000" data-ob="${i}.weight" value="${r.weight}" aria-label="路由权重"></td>
      <td><select class="sel ob-tier-sel" data-ob="${i}.tier" aria-label="优先级层">${[0, 1, 2, 3].map(t => `<option value="${t}" ${Number(r.tier) === t ? 'selected' : ''}>优先级 ${t + 1}</option>`).join('')}</select></td>
    </tr>`;
  }).join('');
}
/* 渠道表单还差什么。返回空字符串表示可以保存 */
function draftTodo(d) {
  const miss = [!d.name.trim() && '名称', !d.url.trim() && 'Base URL', !d.keys.length && '上游密钥'].filter(Boolean);
  return miss.length ? '还差：' + miss.join('、') : '';
}
/* 重置密钥：旧的立刻失效，新的显示一次 */
function renderOverlay(focus) {
  spClose();
  const el = $('#overlay');
  if (!S.ov) { el.innerHTML = ''; document.body.style.overflow = S.navOpen ? 'hidden' : ''; return; }
  const prev = $('.ov-b', el);
  const prevScroll = prev ? prev.scrollTop : 0;
  const v = OV[S.ov.type](S.ov);
  el.innerHTML = `<div class="scrim" data-act="closeOv"></div><div class="${v.kind}" role="dialog" aria-modal="true" aria-labelledby="ov-t" tabindex="-1">
    <div class="ov-h"><div class="ov-title"><h2 id="ov-t">${v.title}</h2>${v.headMeta ? `<div class="ov-meta">${v.headMeta}</div>` : ''}</div><span class="sp"></span>${v.headActions || ''}<button type="button" class="btn ghost icon" data-act="closeOv" aria-label="关闭">${ic('x')}</button></div>${v.subhead || ''}${v.body}${v.foot ? `<div class="ov-f">${v.foot}</div>` : ''}</div>`;
  if (typeof I18N !== 'undefined') I18N.apply(el);
  document.body.style.overflow = 'hidden';
  if (!focus && $('.ov-b', el)) $('.ov-b', el).scrollTop = prevScroll;
  if (focus) ($('[autofocus]', el) || $('[role=dialog]', el))?.focus();
}
function channelDraftSnapshot(d) {
  if (!d) return '';
  return JSON.stringify({
    id: d.id || null,
    name: String(d.name ?? ''),
    proto: String(d.proto ?? 'openai'),
    url: String(d.url ?? ''),
    enabled: d.enabled ?? true,
    concurrency: String(d.concurrency ?? ''),
    load: String(d.load ?? ''),
    maxSessions: String(d.maxSessions ?? ''),
    mult: String(d.mult ?? ''),
    windowLimit: String(d.windowLimit ?? ''),
    dailyLimit: String(d.dailyLimit ?? ''),
    rpmLimit: String(d.rpmLimit ?? ''),
    cat: String(d.cat ?? ''),
    tagText: String(d.tagText ?? ''),
    note: String(d.note ?? ''),
    proxy: String(d.proxy ?? ''),
    clientLock: String(d.clientLock ?? ''),
    upstreamClient: String(d.upstreamClient ?? ''),
    guardSel: String(d.guardSel ?? 'inherit'),
    limitSel: String(d.limitSel ?? 'inherit'),
    autoPruneSel: String(d.autoPruneSel ?? 'inherit'),
    ttfbTimeout: String(d.ttfbTimeout ?? ''),
    totalTimeout: String(d.totalTimeout ?? ''),
    sched: {
      on: String(d.sched?.on) === 'true',
      from: String(d.sched?.from ?? '07:00'),
      to: String(d.sched?.to ?? '19:00'),
      days: String(d.sched?.days ?? 'all'),
      timezone: String(d.sched?.timezone ?? ''),
    },
    keys: (d.keys || []).map(k => ({ id: k.id || null, tail: k.tail || '', enabled: !!k.enabled, hasSecret: Boolean(k.secret) })),
    newKey: String(d.newKey ?? '').trim(),
    avail: [...(d.avail || [])],
  });
}
function isChannelDraftDirty() {
  return S.ov?.type === 'channel' && !!S.draft && S.draftBaseline != null && channelDraftSnapshot(S.draft) !== S.draftBaseline;
}
function openOv(type, id) {
  S.ov = { type, id }; S.draft = null; S.draftBaseline = null;
  if (type === 'channel') {
    S.ov.tab = 'basic';
    S.chModelFilter = 'all';
    const c = chan(id);
    S.draft = c
      ? { ...c, keys: c.keys.map(k => ({ ...k })), avail: [...c.avail], tagText: c.tags.join(', '), sched: { ...(c.sched || { on: false, from: '07:00', to: '19:00', days: 'all' }) }, clientLock: c.clientLock || '', upstreamClient: c.upstreamClient || '', guardSel: c.guard == null ? 'inherit' : c.guard ? 'on' : 'off', limitSel: c.limitGuard == null ? 'inherit' : c.limitGuard ? 'on' : 'off', autoPruneSel: c.autoPruneModels == null ? 'inherit' : c.autoPruneModels ? 'on' : 'off', newKey: '', fresh: [], fetching: false, testing: false }
      : { id: null, name: '', cat: '中转', tagText: '', proto: 'openai', url: '', keys: [], avail: [], newKey: '', fresh: [], fetching: false, testing: false,
          concurrency: 3, load: 1, maxSessions: 0, windowLimit: D.dollars(D.settings.site?.default_window_limit_micros??80000000), windowUsed: 0, mult: 1, sched: { on: false, from: '07:00', to: '19:00', days: 'all' }, clientLock: '', upstreamClient: '', guardSel: 'inherit', limitSel: 'inherit', autoPruneSel: 'inherit', rpmLimit: 0, dailyLimit: 0, proxy: '', note: '', ttfbTimeout: '', totalTimeout: '',
          status: 'ok', succ: null, ttfb: null, balance: '未知' };
    S.draftBaseline = channelDraftSnapshot(S.draft);
    S.modelQuery = '';
  }
  renderOverlay(true);
}
function closeOv() { S.ov = null; S.draft = null; S.draftBaseline = null; S.onboard = null; renderOverlay(); }
function dismissOv() {
  if (S.ov?.returnTo) {
    S.ov = S.ov.returnTo;
    renderOverlay(true);
    return;
  }
  if (isChannelDraftDirty() && typeof confirmAction === 'function') {
    confirmAction('放弃未保存的渠道修改？', '关闭抽屉将丢弃本次渠道编辑中的未保存改动。', () => closeOv(), { yes: '放弃并关闭', returnTo: S.ov });
    return;
  }
  closeOv();
}
const refresh = () => { render(); renderOverlay(); };

/* ---------- 操作 ---------- */
function copyText(text, onFail) {
  const done = () => toast('已复制');
  const fail = () => {
    if (typeof onFail === 'function') onFail();
    else toast('复制失败，请手动选择', 'critical');
  };
  const fallback = () => {
    const ta = Object.assign(document.createElement('textarea'), { value: text });
    ta.setAttribute('readonly', '');
    ta.style.cssText = 'position:fixed;left:-9999px;opacity:0';
    document.body.appendChild(ta);
    ta.select();
    try { ta.setSelectionRange(0, text.length); } catch (_) {}
    let ok = false;
    try { ok = Boolean(document.execCommand('copy')); } catch (_) { ok = false; }
    ta.remove();
    if (ok) done(); else fail();
  };
  if (navigator.clipboard && window.isSecureContext) navigator.clipboard.writeText(text).then(done, fallback); else fallback();
}
const ACT = {
  chTab(el) {
    if (S.ov?.type !== 'channel') return;
    const next = el?.dataset?.tab === 'advanced' ? 'advanced' : 'basic';
    S.ov.tab = next;
    renderOverlay();
    const body = $('#overlay .ov-b');
    if (body) body.scrollTop = 0;
    $(`#overlay #ch-tab-${next}`)?.focus({ preventScroll: true });
  },
  openChAdvanced() {
    ACT.chTab({ dataset: { tab: 'advanced' } });
  },
};
const FORM = {};

/* ---------- 事件 ---------- */
document.addEventListener('click', e => {
  if (!e.target.closest('[data-msel]')) {
    document.querySelectorAll('[data-msel] .msel-drop:not([hidden])').forEach(drop => {
      drop.hidden = true;
      drop.closest('[data-msel]')?.querySelector('.msel-trig')?.setAttribute('aria-expanded', 'false');
    });
  }
  const navLink = e.target.closest('#main-side a[href]');
  if (navLink && S.navOpen) {
    S.navOpen = false;
    syncNavDrawer();
  }
  const navLogs = e.target.closest('a[href="#/admin/logs"], a[href="#/user/logs"]');
  if (navLogs && S.page === 'logs' && location.hash === navLogs.getAttribute('href')) {
    window.relayRefreshLogs?.();
  }
  const el = e.target.closest('[data-act]');
  if (el && !el.disabled) window.relayAction?.(el, e);
});
document.addEventListener('submit', e => {
  const key = e.target.dataset.form;
  if (key) { e.preventDefault(); window.relaySubmit?.(e.target); }
});
document.addEventListener('input', e => window.relayInput?.(e.target));
document.addEventListener('change', e => window.relayChange?.(e.target));

document.addEventListener('keydown', e => {
  if (e.key === 'Escape') {
    const openMsel = [...document.querySelectorAll('[data-msel] .msel-drop:not([hidden])')];
    if (openMsel.length) {
      openMsel.forEach(drop => {
        drop.hidden = true;
        const trig = drop.closest('[data-msel]')?.querySelector('.msel-trig');
        trig?.setAttribute('aria-expanded', 'false');
        trig?.focus();
      });
      return;
    }
    if (S.ov) dismissOv(); else if (S.drOpen) { S.drOpen = null; render(); } else if (S.styleOpen) { S.styleOpen = false; render(); } else if (S.navOpen) { S.navOpen = false; syncNavDrawer(); }
    return;
  }
  const t = e.target;
  if ((e.key === 'ArrowLeft' || e.key === 'ArrowRight') && t.matches && t.matches('.ch-tab[role="tab"]')) {
    e.preventDefault();
    const tabs = [...(t.closest('[role="tablist"]')?.querySelectorAll('[role="tab"]') || [])];
    const i = tabs.indexOf(t);
    if (i >= 0 && tabs.length > 1) {
      const next = tabs[(i + (e.key === 'ArrowRight' ? 1 : -1) + tabs.length) % tabs.length];
      next.click();
    }
    return;
  }
  if (e.key === 'Enter' && t.matches && t.matches('tr[data-act], .rank-row[data-act], .sgb[data-act]')) { e.preventDefault(); t.click(); return; }
  if ((e.key === 'ArrowLeft' || e.key === 'ArrowRight') && t.closest && t.closest('[data-chart]')) {
    const hits = [...t.closest('[data-chart]').querySelectorAll('.hit')], cur = hits.findIndex(x => x.classList.contains('kb'));
    const i = Math.max(0, Math.min(hits.length - 1, cur < 0 ? hits.length - 1 : cur + (e.key === 'ArrowRight' ? 1 : -1)));
    hits.forEach((x, j) => x.classList.toggle('kb', j === i));
    if (!hits.length) return; const r = hits[i].getBoundingClientRect(); showTip(hits[i].dataset.tip, r.right - 8, r.top + 8); e.preventDefault();
  }
});

const tipEl = $('#tip');
function showTip(html, x, y) {
  tipEl.innerHTML = html; tipEl.hidden = false;
  if (typeof I18N !== 'undefined') I18N.apply(tipEl);
  const r = tipEl.getBoundingClientRect();
  let l = x + 14, t = y + 14;
  if (l + r.width > innerWidth - 8) l = x - r.width - 14;
  if (t + r.height > innerHeight - 8) t = y - r.height - 14;
  tipEl.style.left = Math.max(8, l) + 'px'; tipEl.style.top = Math.max(8, t) + 'px';
}
document.addEventListener('mousemove', e => {
  const el = e.target.closest && e.target.closest('[data-tip]');
  if (el) showTip(el.dataset.tip, e.clientX, e.clientY); else if (!$('.hit.kb')) tipEl.hidden = true;
});
document.addEventListener('focusin', e => {
  const t = e.target;
  if (t.matches && t.matches('.rank-row[data-tip]')) { const r = t.getBoundingClientRect(); showTip(t.dataset.tip, r.left + 150, r.bottom - 14); }
});
document.addEventListener('focusout', e => {
  const c = e.target.closest && e.target.closest('[data-chart]');
  if (c) c.querySelectorAll('.hit.kb').forEach(x => x.classList.remove('kb'));
  tipEl.hidden = true;
});

/* ---------- 路由 ---------- */
function parseHash() { return window.relayNavigate?.(); }
let resizeTimer;
/* ---------- 下拉列表 ----------
   系统自带的弹出列表改不了样式（Windows 上和页面风格差很远），点开时换成和日期弹层同一风格的列表。
   原生 <select> 仍然负责保存值、触发 input / change，页面里其他逻辑都不用改。
   带候选项的输入框（data-list 指向一个 <datalist>）也用这个列表，并按已输入的文字过滤。 */
let SP = null;   // { anchor, el, items, hl }
let spPicking = false;   // 选中后会派发 input 事件，这时不要把候选列表又打开
const spAnchor = t => t && t.closest ? t.closest('select.sel, .inp[data-list]') : null;
function spItems(a, filter = false) {
  if (a.tagName === 'SELECT') return [...a.options].map((o, i) => ({ i, value: o.value, text: o.text, disabled: o.disabled, on: o.selected }));
  const dl = document.getElementById(a.dataset.list), q = filter ? a.value.trim().toLowerCase() : '';
  const raw = (dl ? [...dl.options] : []).map(o => ({ value: o.value, text: o.label || o.value, on: o.value === a.value }));
  if (!q) return raw;
  const filtered = raw.filter(x => x.text.toLowerCase().includes(q) || x.value.toLowerCase().includes(q));
  return filtered.length ? filtered : raw;
}
function spOpen(a, filter = false) {
  spClose();
  if (a.disabled) return;
  const items = spItems(a, filter);
  if (!items.length) return;
  const el = document.createElement('div');
  el.className = 'selpop'; el.id = 'selpop'; el.setAttribute('role', 'listbox');
  el.innerHTML = items.map((x, k) => `<div class="selopt${x.on ? ' on' : ''}${x.disabled ? ' dis' : ''}" role="option" id="selopt-${k}" aria-selected="${!!x.on}" aria-disabled="${!!x.disabled}" data-k="${k}" title="${h(x.text)}"><span class="ck16">${x.on ? ic('check', 14) : ''}</span><span class="t">${h(x.text)}</span></div>`).join('');
  if (typeof I18N !== 'undefined') I18N.apply(el);
  document.body.appendChild(el);
  SP = { anchor: a, el, items, hl: Math.max(0, items.findIndex(x => x.on)) };
  a.setAttribute('aria-expanded', 'true'); a.setAttribute('aria-controls', 'selpop');
  spPlace(); spHl(SP.hl, true);
}
/* 放在控件正下方；下面放不下且上面更宽敞时往上弹 */
function spPlace() {
  const { anchor, el } = SP, r = anchor.getBoundingClientRect();
  const vh = window.visualViewport?.height || innerHeight, vw = window.visualViewport?.width || innerWidth;
  const below = vh - r.bottom - 12, above = r.top - 12, up = below < 200 && above > below;
  const maxW = Math.min(vw - 16, Math.max(r.width, 460));
  el.style.minWidth = Math.min(r.width, maxW) + 'px';
  el.style.maxWidth = maxW + 'px';
  el.style.maxHeight = Math.max(120, Math.min(320, up ? above : below)) + 'px';
  el.style.left = Math.max(8, Math.min(r.left, vw - el.offsetWidth - 8)) + 'px';
  el.style.top = (up ? Math.max(8, r.top - 4 - el.offsetHeight) : r.bottom + 4) + 'px';
  el.classList.toggle('up', up);
}
function spHl(k, scroll) {
  const opts = SP.el.children;
  if (opts[SP.hl]) opts[SP.hl].classList.remove('hl');
  SP.hl = k;
  if (!opts[k]) return;
  opts[k].classList.add('hl');
  SP.anchor.setAttribute('aria-activedescendant', opts[k].id);
  if (scroll) opts[k].scrollIntoView({ block: 'nearest' });
}
function spMove(d) {
  const n = SP.items.length;
  let k = SP.hl;
  for (let s = 0; s < n; s++) { const nk = Math.max(0, Math.min(n - 1, k + d)); if (nk === k) break; k = nk; if (!SP.items[k].disabled) break; }
  if (!SP.items[k].disabled) spHl(k, true);
}
function spPick(k) {
  const { anchor: a, items } = SP, x = items[k];
  if (!x || x.disabled) return;
  spClose();
  a.focus({ preventScroll: true });
  if (a.tagName === 'SELECT') { if (a.selectedIndex === x.i) return; a.selectedIndex = x.i; }
  else { if (a.value === x.value) return; a.value = x.value; }
  spPicking = true;
  try { a.dispatchEvent(new Event('input', { bubbles: true })); a.dispatchEvent(new Event('change', { bubbles: true })); } finally { spPicking = false; }
}
function spClose() {
  if (!SP) return;
  const a = SP.anchor;
  SP.el.remove(); SP = null;
  a.setAttribute('aria-expanded', 'false'); a.removeAttribute('aria-activedescendant');
}
const isTouchCoarse = () => typeof matchMedia === 'function' && matchMedia('(pointer: coarse)').matches;
window.addEventListener('mousedown', e => {
  if (e.button !== 0) return;
  if (SP && SP.el.contains(e.target)) { e.preventDefault(); return; }   // 焦点留在控件上
  const a = spAnchor(e.target);
  if (a && a.tagName === 'SELECT') {
    if (isTouchCoarse()) { spClose(); return; } // 手机触摸屏使用系统原生下拉选择器，避免双弹层与焦点冲突
    e.preventDefault();
    if (SP && SP.anchor === a) spClose(); else { a.focus({ preventScroll: true }); spOpen(a); }
    return;
  }
  if (a) { if (!SP || SP.anchor !== a) setTimeout(() => { if (document.activeElement === a) spOpen(a); }); return; }
  spClose();
}, true);
window.addEventListener('click', e => {
  if (!SP || !SP.el.contains(e.target)) return;
  e.stopPropagation();
  const o = e.target.closest('.selopt');
  if (o) spPick(+o.dataset.k);
}, true);
window.addEventListener('mousemove', e => {
  if (!SP || !SP.el.contains(e.target)) return;
  const o = e.target.closest('.selopt');
  if (o && +o.dataset.k !== SP.hl && !o.classList.contains('dis')) spHl(+o.dataset.k);
}, true);
window.addEventListener('keydown', e => {
  const a = spAnchor(e.target);
  if (!a) return;
  if (SP && SP.anchor === a) {
    const k = e.key;
    if (k === 'ArrowDown' || k === 'ArrowUp') { e.preventDefault(); spMove(k === 'ArrowDown' ? 1 : -1); }
    else if (k === 'Home' || k === 'End') { e.preventDefault(); spHl(k === 'Home' ? 0 : SP.items.length - 1, true); }
    else if (k === 'Enter' || (k === ' ' && a.tagName === 'SELECT')) { e.preventDefault(); e.stopPropagation(); spPick(SP.hl); }
    else if (k === 'Escape') { e.preventDefault(); e.stopPropagation(); spClose(); }
    else if (k === 'Tab') spClose();
    else if (a.tagName === 'SELECT' && k.length === 1 && !e.ctrlKey && !e.metaKey) {
      /* 按字母跳到下一个以它开头的选项 */
      e.preventDefault();
      const n = SP.items.length, ch = k.toLowerCase();
      for (let s = 1; s <= n; s++) { const j = (SP.hl + s) % n; if (!SP.items[j].disabled && SP.items[j].text.toLowerCase().startsWith(ch)) { spHl(j, true); break; } }
    }
    return;
  }
  if (a.tagName === 'SELECT' ? ['ArrowDown', 'ArrowUp', 'Enter', ' ', 'F4'].includes(e.key) : e.key === 'ArrowDown') { e.preventDefault(); spOpen(a); }
}, true);
window.addEventListener('input', e => { const a = spAnchor(e.target); if (a && a.tagName !== 'SELECT' && !spPicking) spOpen(a, true); }, true);
window.addEventListener('focusout', e => { if (SP && e.target === SP.anchor) setTimeout(() => { if (SP && document.activeElement !== SP.anchor) spClose(); }); }, true);
/* 页面或抽屉滚动时列表跟着控件走；控件滚出可见区域才收起 */
window.addEventListener('scroll', e => {
  if (!SP || SP.el.contains(e.target)) return;
  const r = SP.anchor.getBoundingClientRect();
  if (!SP.anchor.isConnected || r.bottom < 0 || r.top > innerHeight) spClose(); else spPlace();
}, true);
window.addEventListener('resize', () => { if (SP) { if (SP.anchor.isConnected) spPlace(); else spClose(); } });

window.addEventListener('resize', () => {
  if (S.navOpen && innerWidth > 820) { S.navOpen = false; syncNavDrawer(); }
  clearTimeout(resizeTimer);
  resizeTimer = setTimeout(() => { drawCharts(); pinPagedCols(); }, 120);
});
let navTouchStart = null;
document.addEventListener('touchstart', e => {
  if (!S.navOpen || e.touches.length !== 1) return;
  const t = e.touches[0];
  navTouchStart = { x: t.clientX, y: t.clientY };
}, { passive: true });
document.addEventListener('touchend', e => {
  if (!navTouchStart || !S.navOpen || !e.changedTouches.length) { navTouchStart = null; return; }
  const t = e.changedTouches[0];
  const dx = t.clientX - navTouchStart.x, dy = Math.abs(t.clientY - navTouchStart.y);
  navTouchStart = null;
  if (dx < -56 && dy < 70) { S.navOpen = false; syncNavDrawer(); }
}, { passive: true });
window.addEventListener('hashchange', () => parseHash());
