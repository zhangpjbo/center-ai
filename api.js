'use strict';
class RelayError extends Error {
  constructor(message, status, code) { super(message); this.status = status; this.code = code; }
}
const API = {
  user: null, csrf: null,
  async request(path, options = {}) {
    if (!path.startsWith('/api/') && !path.startsWith('/v1/')) throw new Error('接口地址无效');
    const {body, raw = false, ...rest} = options;
    const method = rest.method || (body === undefined ? 'GET' : 'POST');
    const headers = new Headers(rest.headers || {});
    let payload = body;
    if (body !== undefined && !(body instanceof Blob) && !(body instanceof ArrayBuffer)) {
      headers.set('Content-Type', 'application/json'); payload = JSON.stringify(body);
    }
    if (!['GET', 'HEAD'].includes(method) && this.csrf) headers.set('X-CSRF-Token', this.csrf);
    const response = await fetch(path, {...rest, method, headers, body: payload, credentials: 'same-origin', redirect: 'error'});
    if (!response.ok) {
      let error;
      try { const data=await response.json();error=data.error; if(error)error.request_id=error.request_id||data.request_id; } catch (_) { /* Do not render proxy HTML errors. */ }
      if (response.status === 401 && !['/api/auth/login','/api/auth/register'].includes(path)) {
        this.user = null; this.csrf = null; window.dispatchEvent(new Event('relay-session-expired'));
      }
      const failure=new RelayError(error?.message||`请求失败（HTTP ${response.status}）`,response.status,error?.code);failure.requestId=response.headers.get('x-request-id')||error?.request_id;throw failure;
    }
    if (raw) return response;
    return response.status === 204 ? {} : response.json();
  },
  get(path) { return this.request(path); },
  post(path, body) { return this.request(path, {method: 'POST', body}); },
  patch(path, body) { return this.request(path, {method: 'PATCH', body}); },
  delete(path) { return this.request(path, {method: 'DELETE'}); },
  async identify() {
    const data = await this.get('/api/auth/me'); this.user = data.user; this.csrf = data.csrf_token; return this.user;
  },
  async login(email, password) {
    const data = await this.post('/api/auth/login', {email, password}); this.user = data.user; this.csrf = data.csrf_token; return this.user;
  },
  async all(path, query = {}) {
    const fetchPage = async page => {
      const params = new URLSearchParams();
      for (const [key, value] of Object.entries({...query, page, limit: 100})) if (value != null && value !== '') params.set(key, String(value));
      const data = await this.get(`${path}?${params}`);
      if (!Array.isArray(data.items) || !Number.isFinite(data.total)) throw new Error('列表响应格式无效');
      return data;
    };
    const first = await fetchPage(1);
    const items = [...first.items];
    if (items.length >= first.total) return items;
    if (!first.items.length) throw new Error('数据在读取期间发生变化，请刷新重试');
    const pages = Math.ceil(first.total / 100);
    for (let start = 2; start <= pages; start += 4) {
      const batch = [];
      for (let page = start; page < start + 4 && page <= pages; page++) batch.push(fetchPage(page));
      const results = await Promise.all(batch);
      for (const data of results) {
        if (!data.items.length && items.length < data.total) throw new Error('数据在读取期间发生变化，请刷新重试');
        items.push(...data.items);
      }
    }
    return items;
  },
  async download(path, filename) {
    const response = await this.request(path, {raw: true});
    const url = URL.createObjectURL(await response.blob());
    const link = Object.assign(document.createElement('a'), {href: url, download: filename});
    document.body.append(link); link.click(); link.remove(); setTimeout(() => URL.revokeObjectURL(url), 1000);
  },
};
