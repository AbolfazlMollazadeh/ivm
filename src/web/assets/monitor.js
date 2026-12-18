/* IVM — Server & Network page and Overview sections (Phase 3).
 * Shows only real stored measurements. Gaps stay gaps; missing values show
 * their reason; nothing is interpolated or invented. */
'use strict';
(() => {
  const I = window.IVM;
  if (!I) return;
  const { t, num, esc, $, $$ } = I;

  I.addStrings({
    en: {
      'srv.title': 'Server & Network', 'srv.sample': 'Latest sample', 'srv.every': 'every {n} s', 'srv.scope': 'Scope',
      'srv.cpu': 'CPU', 'srv.mem': 'Memory', 'srv.swap': 'Swap', 'srv.load': 'Load (1/5/15 min)', 'srv.cores': 'cores',
      'srv.user': 'user', 'srv.system': 'system', 'srv.iowait': 'I/O wait', 'srv.steal': 'steal',
      'srv.available': 'available', 'srv.used': 'used', 'srv.of': 'of', 'srv.fs': 'Filesystems', 'srv.mount': 'Mount',
      'srv.free': 'Free', 'srv.disks': 'Disk activity', 'srv.read': 'read', 'srv.write': 'write', 'srv.net': 'Network interfaces',
      'srv.iface': 'Interface', 'srv.kind': 'Type', 'srv.rx': 'Receive', 'srv.tx': 'Send', 'srv.errs': 'Errors/s', 'srv.drops': 'Drops/s',
      'srv.psi': 'Pressure (time stalled, avg 10 s)', 'srv.history': 'History', 'srv.capacity': 'Capacity', 'srv.noCapacity': 'No sustained pressure in the current windows.',
      'srv.unavailable': 'unavailable', 'srv.baseline': 'first reading (rate needs a second sample)', 'srv.counter_reset': 'counter reset',
      'srv.chart.cpu': 'CPU utilization', 'srv.chart.mem': 'Memory available', 'srv.chart.fs': 'Root filesystem used',
      'srv.chart.rx': 'Receive rate', 'srv.chart.tx': 'Send rate', 'srv.gaps': 'Gaps mean no data was collected; they are not counted as up or down.',
      'srv.nodata': 'No data for this period yet.',
      'kind.physical': 'physical', 'kind.virtual': 'virtual', 'kind.loopback': 'loopback', 'kind.bridge_member': 'bridge member',
      'tg.title': 'Network checks', 'tg.add': 'Add a check', 'tg.name': 'Name', 'tg.group': 'Group', 'tg.protocol': 'Protocol',
      'tg.host': 'Host or IP', 'tg.port': 'Port', 'tg.path': 'Path (HTTP)', 'tg.expect': 'Expected (status|marker, or DNS address)',
      'tg.families': 'Address family', 'tg.interval': 'Interval (s)', 'tg.timeout': 'Timeout (ms)',
      'tg.approve': 'I approve IVM checking this destination from this server.', 'tg.save': 'Add check', 'tg.cancel': 'Cancel',
      'tg.domestic': 'domestic', 'tg.international': 'international', 'tg.custom': 'custom', 'tg.both': 'IPv4 + IPv6',
      'tg.empty': 'No checks yet. Add destinations you want IVM to measure; IVM never scans or discovers targets by itself.',
      'tg.result': 'Latest', 'tg.lastok': 'Last success', 'tg.avail': 'Availability', 'tg.cov': 'Coverage', 'tg.actions': 'Actions',
      'tg.disable': 'Disable', 'tg.enable': 'Enable', 'tg.remove': 'Remove', 'tg.confirmRemove': 'Remove this check and its local history? Nothing outside IVM changes.',
      'tg.nodata': 'No data', 'tg.disabled': 'disabled', 'tg.stale': 'stale', 'tg.window': 'Window',
      'out.ok': 'ok', 'out.failed': 'failed', 'out.unknown': 'unknown',
      'dx.title': 'Diagnosis', 'dx.none': 'No findings from the current fresh results.', 'dx.confidence': 'confidence',
      'dx.facts': 'Evidence', 'dx.alt': 'Other possible causes', 'dx.next': 'Next check',
      'conf.low': 'low', 'conf.medium': 'medium', 'conf.high': 'high',
      'ov.pressure': 'Host pressure', 'ov.reach': 'Reachability from this server', 'ov.addFirst': 'Add your first network check',
      'ov.checks': '{ok} ok · {failed} failed · {unknown} unknown', 'ov.recs': 'recommendation(s)',
    },
    fa: {
      'srv.title': 'سرور و شبکه', 'srv.sample': 'آخرین نمونه', 'srv.every': 'هر {n} ثانیه', 'srv.scope': 'دامنه',
      'srv.cpu': 'پردازنده', 'srv.mem': 'حافظه', 'srv.swap': 'حافظه مجازی', 'srv.load': 'بار (۱/۵/۱۵ دقیقه)', 'srv.cores': 'هسته',
      'srv.user': 'کاربر', 'srv.system': 'سیستم', 'srv.iowait': 'انتظار ورودی/خروجی', 'srv.steal': 'ربایش',
      'srv.available': 'در دسترس', 'srv.used': 'مصرف‌شده', 'srv.of': 'از', 'srv.fs': 'سامانه‌های پرونده', 'srv.mount': 'محل اتصال',
      'srv.free': 'آزاد', 'srv.disks': 'فعالیت دیسک', 'srv.read': 'خواندن', 'srv.write': 'نوشتن', 'srv.net': 'رابط‌های شبکه',
      'srv.iface': 'رابط', 'srv.kind': 'نوع', 'srv.rx': 'دریافت', 'srv.tx': 'ارسال', 'srv.errs': 'خطا/ثانیه', 'srv.drops': 'دورریز/ثانیه',
      'srv.psi': 'فشار (زمان معطلی، میانگین ۱۰ ثانیه)', 'srv.history': 'تاریخچه', 'srv.capacity': 'ظرفیت', 'srv.noCapacity': 'در بازه‌های فعلی فشار پایداری دیده نشد.',
      'srv.unavailable': 'در دسترس نیست', 'srv.baseline': 'نخستین خوانش (نرخ به نمونه دوم نیاز دارد)', 'srv.counter_reset': 'بازنشانی شمارنده',
      'srv.chart.cpu': 'بهره‌وری پردازنده', 'srv.chart.mem': 'حافظه در دسترس', 'srv.chart.fs': 'مصرف سامانه پرونده ریشه',
      'srv.chart.rx': 'نرخ دریافت', 'srv.chart.tx': 'نرخ ارسال', 'srv.gaps': 'فاصله‌ها یعنی داده‌ای جمع‌آوری نشده است؛ نه روشن حساب می‌شوند نه خاموش.',
      'srv.nodata': 'هنوز داده‌ای برای این بازه نیست.',
      'kind.physical': 'فیزیکی', 'kind.virtual': 'مجازی', 'kind.loopback': 'حلقه‌بازگشت', 'kind.bridge_member': 'عضو پل',
      'tg.title': 'بررسی‌های شبکه', 'tg.add': 'افزودن بررسی', 'tg.name': 'نام', 'tg.group': 'گروه', 'tg.protocol': 'پروتکل',
      'tg.host': 'میزبان یا IP', 'tg.port': 'درگاه', 'tg.path': 'مسیر (HTTP)', 'tg.expect': 'مقدار مورد انتظار (وضعیت|نشانه، یا نشانی DNS)',
      'tg.families': 'خانواده نشانی', 'tg.interval': 'فاصله (ثانیه)', 'tg.timeout': 'مهلت (میلی‌ثانیه)',
      'tg.approve': 'تأیید می‌کنم که IVM این مقصد را از همین سرور بررسی کند.', 'tg.save': 'افزودن بررسی', 'tg.cancel': 'انصراف',
      'tg.domestic': 'داخلی', 'tg.international': 'بین‌المللی', 'tg.custom': 'سفارشی', 'tg.both': 'IPv4 و IPv6',
      'tg.empty': 'هنوز بررسی‌ای اضافه نشده است. مقصدهایی را که می‌خواهید IVM اندازه بگیرد اضافه کنید؛ IVM هرگز خودش شبکه را پویش نمی‌کند یا مقصد کشف نمی‌کند.',
      'tg.result': 'آخرین نتیجه', 'tg.lastok': 'آخرین موفقیت', 'tg.avail': 'دسترس‌پذیری', 'tg.cov': 'پوشش', 'tg.actions': 'اقدام‌ها',
      'tg.disable': 'غیرفعال', 'tg.enable': 'فعال', 'tg.remove': 'حذف', 'tg.confirmRemove': 'این بررسی و تاریخچه محلی آن حذف شود؟ هیچ چیزی بیرون از IVM تغییر نمی‌کند.',
      'tg.nodata': 'بدون داده', 'tg.disabled': 'غیرفعال', 'tg.stale': 'کهنه', 'tg.window': 'بازه',
      'out.ok': 'سالم', 'out.failed': 'ناموفق', 'out.unknown': 'نامعلوم',
      'dx.title': 'عیب‌یابی', 'dx.none': 'نتایج تازه فعلی یافته‌ای ندارند.', 'dx.confidence': 'اطمینان',
      'dx.facts': 'شواهد', 'dx.alt': 'علت‌های احتمالی دیگر', 'dx.next': 'بررسی بعدی',
      'conf.low': 'کم', 'conf.medium': 'متوسط', 'conf.high': 'زیاد',
      'ov.pressure': 'فشار روی سرور', 'ov.reach': 'دسترس‌پذیری از این سرور', 'ov.addFirst': 'نخستین بررسی شبکه را اضافه کنید',
      'ov.checks': '{ok} سالم · {failed} ناموفق · {unknown} نامعلوم', 'ov.recs': 'پیشنهاد',
    },
  });

  // ----------------------------------------------------------- formatting
  const fmtNum = (v, d = 1) => (v == null ? '-' : new Intl.NumberFormat(I.lang() === 'fa' ? 'fa-IR' : 'en-US', { maximumFractionDigits: d, minimumFractionDigits: 0 }).format(v));
  function fmtBytes(b, perSec) {
    if (b == null) return '-';
    const u = ['B', 'KiB', 'MiB', 'GiB', 'TiB', 'PiB'];
    let i = 0;
    let v = b;
    while (Math.abs(v) >= 1024 && i < u.length - 1) { v /= 1024; i += 1; }
    return `${fmtNum(v, v >= 100 ? 0 : 1)} ${u[i]}${perSec ? '/s' : ''}`;
  }
  function fmtValue(v, unit) {
    if (v == null) return '-';
    if (unit === 'percent') return `${fmtNum(v)}%`;
    if (unit === 'bytes') return fmtBytes(v, false);
    if (unit === 'bytes_per_second') return fmtBytes(v, true);
    if (unit === 'milliseconds') return `${fmtNum(v)} ms`;
    return fmtNum(v, 2);
  }
  const reasonText = (r) => (r === 'baseline' || r === 'counter_reset' ? t('srv.' + r) : `${t('srv.unavailable')} (${r})`);
  function valueOrReason(lv) {
    if (!lv) return `<span class="empty">${esc(t('srv.unavailable'))}</span>`;
    if (lv.value == null) return `<span class="empty">${esc(reasonText(lv.reason))}</span>`;
    return `<span class="ltr">${esc(fmtValue(lv.value, lv.unit))}</span>`;
  }

  // ---------------------------------------------------------------- chart
  // Draws real points only. A gap (missing bucket, or a sample with no
  // value) breaks the line and is shaded; nothing is interpolated.
  function chart(el, data, opts) {
    const W = 600, H = 170, L = 46, R = 8, T = 10, B = 24;
    if (!data || !data.points || data.points.filter((p) => p.avg != null).length === 0) {
      el.innerHTML = `<p class="empty">${esc(t('srv.nodata'))}</p>`;
      return;
    }
    const pts = data.points;
    const x0 = data.from_ms, x1 = data.to_ms;
    const vals = pts.map((p) => p.max).filter((v) => v != null);
    let ymax = opts.unit === 'percent' ? 100 : Math.max(...vals) * 1.15 || 1;
    const ymin = 0;
    const sx = (x) => L + ((x - x0) / (x1 - x0)) * (W - L - R);
    const sy = (y) => T + (1 - (y - ymin) / (ymax - ymin)) * (H - T - B);
    const segs = [];
    let cur = [];
    const gaps = [];
    let prevT = x0;
    for (const p of pts) {
      if (p.t - prevT > data.step_ms * 1.5) {
        gaps.push([prevT, p.t]);
        if (cur.length) { segs.push(cur); cur = []; }
      }
      if (p.avg == null) {
        if (cur.length) { segs.push(cur); cur = []; }
      } else {
        cur.push(p);
      }
      prevT = p.t;
    }
    if (x1 - prevT > data.step_ms * 2.5) gaps.push([prevT, x1]);
    if (cur.length) segs.push(cur);
    const gapRects = gaps.map(([a, b]) => `<rect class="gap" x="${sx(a).toFixed(1)}" y="${T}" width="${Math.max(1, sx(b) - sx(a)).toFixed(1)}" height="${H - T - B}"/>`).join('');
    const lines = segs.map((s) => s.length === 1
      ? `<circle class="pt" cx="${sx(s[0].t).toFixed(1)}" cy="${sy(s[0].avg).toFixed(1)}" r="2"/>`
      : `<polyline class="line" points="${s.map((p) => `${sx(p.t).toFixed(1)},${sy(p.avg).toFixed(1)}`).join(' ')}"/>`).join('');
    const tick = (v) => `<text class="ax" x="${L - 6}" y="${sy(v).toFixed(1)}" text-anchor="end" dominant-baseline="middle">${esc(fmtValue(v, opts.unit))}</text><line class="grid" x1="${L}" x2="${W - R}" y1="${sy(v).toFixed(1)}" y2="${sy(v).toFixed(1)}"/>`;
    const tf = (ms) => new Intl.DateTimeFormat(I.lang() === 'fa' ? 'fa-IR' : 'en-GB', data.range === '1h' || data.range === '1d' ? { hour: '2-digit', minute: '2-digit' } : { month: 'short', day: 'numeric' }).format(new Date(ms));
    el.innerHTML = `
      <div class="chart-head"><strong>${esc(opts.title)}</strong> <span class="empty ltr">${esc(data.range)} · ${esc(data.source)}</span></div>
      <div class="chart-box" dir="ltr">
        <svg viewBox="0 0 ${W} ${H}" role="img" aria-label="${esc(opts.title)}" preserveAspectRatio="none">
          ${tick(ymin)}${tick(ymax / 2)}${tick(ymax)}
          ${gapRects}${lines}
          <text class="ax" x="${L}" y="${H - 6}">${esc(tf(x0))}</text>
          <text class="ax" x="${W - R}" y="${H - 6}" text-anchor="end">${esc(tf(x1))}</text>
          <line class="cursor" x1="0" x2="0" y1="${T}" y2="${H - B}" visibility="hidden"/>
        </svg>
        <div class="tip" hidden></div>
      </div>`;
    const svg = el.querySelector('svg');
    const tip = el.querySelector('.tip');
    const cursor = el.querySelector('.cursor');
    const real = pts.filter((p) => p.avg != null);
    const show = (clientX) => {
      const r = svg.getBoundingClientRect();
      const x = x0 + ((clientX - r.left) / r.width * W - L) / (W - L - R) * (x1 - x0);
      let best = null;
      for (const p of real) if (!best || Math.abs(p.t - x) < Math.abs(best.t - x)) best = p;
      if (!best || Math.abs(best.t - x) > data.step_ms * 1.5) { tip.hidden = true; cursor.setAttribute('visibility', 'hidden'); return; }
      cursor.setAttribute('x1', sx(best.t)); cursor.setAttribute('x2', sx(best.t)); cursor.setAttribute('visibility', 'visible');
      const range = best.min !== best.max ? ` (${fmtValue(best.min, opts.unit)}–${fmtValue(best.max, opts.unit)})` : '';
      tip.textContent = `${I.fmtTime(new Date(best.t).toISOString())}: ${fmtValue(best.avg, opts.unit)}${range}`;
      tip.hidden = false;
    };
    svg.addEventListener('pointermove', (e) => show(e.clientX));
    svg.addEventListener('pointerdown', (e) => show(e.clientX));
    svg.addEventListener('pointerleave', () => { tip.hidden = true; cursor.setAttribute('visibility', 'hidden'); });
  }

  // ------------------------------------------------------------- server
  let range = '1h';
  let formOpen = false;
  async function handle(r) {
    if (r.status === 401) { I.onUnauthorized(); return null; }
    return r.status >= 200 && r.status < 300 ? r.data : null;
  }
  const by = (latest, kind, subject) => latest.find((l) => l.kind === kind && (subject == null || l.subject === subject));

  async function renderServer(isRefresh) {
    const page = $('#page');
    if (I.current() !== 'server') return;
    if (isRefresh && formOpen) return; // never wipe a half-filled form
    const [srv, tg, dx] = await Promise.all([
      I.api('/api/v1/server').then(handle),
      I.api('/api/v1/targets?range=' + (range === '1h' ? '1d' : range)).then(handle),
      I.api('/api/v1/diagnosis').then(handle),
    ]);
    if (I.current() !== 'server') return;
    if (!srv) { page.innerHTML = `<h1>${esc(t('srv.title'))}</h1><p class="status bad">${esc(t('ov.error'))}</p>`; return; }
    const L = srv.latest;
    const g = (k, s) => by(L, k, s);
    const fsRows = L.filter((l) => l.kind === 'host.fs.used_pct').map((l) => {
      const free = by(L, 'host.fs.free', l.subject);
      const size = by(L, 'host.fs.size', l.subject);
      return `<tr><td class="ltr">${esc(l.subject)}</td><td>${valueOrReason(l)}</td><td>${valueOrReason(free)}</td><td>${valueOrReason(size)}</td></tr>`;
    }).join('');
    const ifaces = [...new Set(L.filter((l) => l.kind === 'host.net.rx_bps').map((l) => l.subject))];
    const netRows = ifaces.map((s) => {
      const [name, kind] = s.split('|');
      return `<tr><td class="ltr">${esc(name)}</td><td>${esc(t('kind.' + kind))}</td><td>${valueOrReason(by(L, 'host.net.rx_bps', s))}</td><td>${valueOrReason(by(L, 'host.net.tx_bps', s))}</td><td>${valueOrReason(by(L, 'host.net.errors_ps', s))}</td><td>${valueOrReason(by(L, 'host.net.drops_ps', s))}</td></tr>`;
    }).join('');
    const disks = [...new Set(L.filter((l) => l.kind === 'host.disk.read_bps').map((l) => l.subject))];
    const diskRows = disks.map((d) => `<tr><td class="ltr">${esc(d)}</td><td>${valueOrReason(by(L, 'host.disk.read_bps', d))}</td><td>${valueOrReason(by(L, 'host.disk.write_bps', d))}</td></tr>`).join('');
    const phys = ifaces.find((s) => s.endsWith('|physical')) || ifaces.find((s) => !s.endsWith('|loopback'));
    const recs = srv.capacity || [];
    page.innerHTML = `
      <h1>${esc(t('srv.title'))} <span class="badge ${esc(srv.freshness)}">${esc(t('state.' + srv.freshness))}</span></h1>
      <p class="empty">${esc(t('srv.sample'))}: ${esc(srv.sampled_at_ms ? I.fmtTime(new Date(srv.sampled_at_ms).toISOString()) : t('ov.never'))} · ${esc(t('srv.every', { n: num(srv.interval_seconds) }))} · ${esc(t('srv.scope'))}: ${esc(srv.observer.scope)} · ${esc(srv.observer.label)}</p>
      <div class="grid">
        <section class="panel"><h2>${esc(t('srv.cpu'))}</h2>
          <div class="metric">${valueOrReason(g('host.cpu.util', 'cpu'))}</div>
          <dl class="kv">
            <dt>${esc(t('srv.user'))}</dt><dd>${valueOrReason(g('host.cpu.user', 'cpu'))}</dd>
            <dt>${esc(t('srv.system'))}</dt><dd>${valueOrReason(g('host.cpu.system', 'cpu'))}</dd>
            <dt>${esc(t('srv.iowait'))}</dt><dd>${valueOrReason(g('host.cpu.iowait', 'cpu'))}</dd>
            <dt>${esc(t('srv.steal'))}</dt><dd>${valueOrReason(g('host.cpu.steal', 'cpu'))}</dd>
            <dt>${esc(t('srv.load'))}</dt><dd class="ltr">${['1m', '5m', '15m'].map((k) => esc(fmtValue((g('host.load.' + k) || {}).value, 'count'))).join(' / ')} · ${esc(fmtNum((g('host.cpu.count') || {}).value, 0))} ${esc(t('srv.cores'))}</dd>
          </dl>
        </section>
        <section class="panel"><h2>${esc(t('srv.mem'))}</h2>
          <div class="metric">${valueOrReason(g('host.mem.available_pct'))} <span class="empty">${esc(t('srv.available'))}</span></div>
          <dl class="kv">
            <dt>${esc(t('srv.available'))}</dt><dd>${valueOrReason(g('host.mem.available'))}</dd>
            <dt>${esc(t('srv.used'))}</dt><dd>${valueOrReason(g('host.mem.used'))} ${esc(t('srv.of'))} ${valueOrReason(g('host.mem.total'))}</dd>
            <dt>${esc(t('srv.swap'))}</dt><dd>${valueOrReason(g('host.swap.used'))} ${esc(t('srv.of'))} ${valueOrReason(g('host.swap.total'))}</dd>
          </dl>
        </section>
        <section class="panel"><h2>${esc(t('srv.psi'))}</h2>
          <dl class="kv">
            <dt>CPU</dt><dd>${valueOrReason(g('host.psi.cpu_some'))}</dd>
            <dt>${esc(t('srv.mem'))}</dt><dd>${valueOrReason(g('host.psi.mem_some'))}</dd>
            <dt>I/O</dt><dd>${valueOrReason(g('host.psi.io_some'))}</dd>
          </dl>
        </section>
      </div>
      <section class="panel wide"><h2>${esc(t('srv.capacity'))}</h2>${recs.length ? recs.map((r) => `
          <div class="finding ${esc(r.severity)}"><strong>${esc(r.metric)} <span class="ltr">${esc(r.subject)}</span></strong>
          <p>${esc(r.finding)}</p>
          <p class="empty ltr">${esc(r.assessment.threshold)} · ${esc(num(r.assessment.window_s))} s · min ${esc(fmtNum(r.assessment.min))} / avg ${esc(fmtNum(r.assessment.avg))} / max ${esc(fmtNum(r.assessment.max))} · coverage ${esc(fmtNum(r.assessment.coverage_pct, 0))}%</p>
          <p>${esc(t('dx.next'))}: ${esc(r.next_check)}</p></div>`).join('') : `<p class="empty">${esc(t('srv.noCapacity'))}</p>`}
      </section>
      <section class="panel wide"><h2>${esc(t('srv.history'))}</h2>
        <div class="select-row" role="group" aria-label="${esc(t('tg.window'))}">${['1h', '1d', '7d', '30d'].map((r) => `<button type="button" data-range="${r}" aria-pressed="${r === range}">${r}</button>`).join('')}</div>
        <div class="charts">
          <div class="chart" id="ch-cpu"></div><div class="chart" id="ch-mem"></div>
          <div class="chart" id="ch-fs"></div><div class="chart" id="ch-rx"></div>
        </div>
        <p class="empty">${esc(t('srv.gaps'))}</p>
      </section>
      <div class="grid">
        <section class="panel"><h2>${esc(t('srv.fs'))}</h2><div class="table-wrap"><table><thead><tr><th>${esc(t('srv.mount'))}</th><th>${esc(t('srv.used'))}</th><th>${esc(t('srv.free'))}</th><th>Size</th></tr></thead><tbody>${fsRows}</tbody></table></div></section>
        <section class="panel"><h2>${esc(t('srv.disks'))}</h2><div class="table-wrap"><table><thead><tr><th>Device</th><th>${esc(t('srv.read'))}</th><th>${esc(t('srv.write'))}</th></tr></thead><tbody>${diskRows}</tbody></table></div></section>
      </div>
      <section class="panel wide"><h2>${esc(t('srv.net'))}</h2><div class="table-wrap"><table><thead><tr><th>${esc(t('srv.iface'))}</th><th>${esc(t('srv.kind'))}</th><th>${esc(t('srv.rx'))}</th><th>${esc(t('srv.tx'))}</th><th>${esc(t('srv.errs'))}</th><th>${esc(t('srv.drops'))}</th></tr></thead><tbody>${netRows}</tbody></table></div></section>
      <section class="panel wide" id="targets"></section>
      <section class="panel wide" id="diagnosis"></section>`;
    $$('[data-range]', page).forEach((b) => b.addEventListener('click', () => { range = b.dataset.range; renderServer(); }));
    const series = [
      ['#ch-cpu', 'host.cpu.util', 'cpu', t('srv.chart.cpu'), 'percent'],
      ['#ch-mem', 'host.mem.available_pct', 'memory', t('srv.chart.mem'), 'percent'],
      ['#ch-fs', 'host.fs.used_pct', '/', t('srv.chart.fs'), 'percent'],
    ];
    if (phys) series.push(['#ch-rx', 'host.net.rx_bps', phys, `${t('srv.chart.rx')} · ${phys.split('|')[0]}`, 'bytes_per_second']);
    await Promise.all(series.map(async ([sel, kind, subject, title, unit]) => {
      const r = await I.api(`/api/v1/metrics?kind=${encodeURIComponent(kind)}&subject=${encodeURIComponent(subject)}&range=${range}`);
      const el = $(sel, page);
      if (el) chart(el, r.status === 200 ? r.data : null, { title, unit });
    }));
    renderTargets($('#targets', page), tg);
    renderDiagnosis($('#diagnosis', page), dx);
  }

  function badge(outcome) { return `<span class="badge ${outcome === 'ok' ? 'ok' : outcome === 'failed' ? 'error' : 'stale'}">${esc(t('out.' + outcome))}</span>`; }

  function renderTargets(el, data) {
    const list = (data && data.targets) || [];
    const rows = list.flatMap(({ target: tt, families }) => families.map((f) => {
      const l = f.latest;
      const res = !tt.enabled ? `<span class="badge stale">${esc(t('tg.disabled'))}</span>`
        : !l ? `<span class="empty">${esc(t('tg.nodata'))}</span>`
        : `${badge(l.outcome)}${f.fresh ? '' : ` <span class="badge stale">${esc(t('tg.stale'))}</span>`} <span class="empty ltr">${esc(l.stage)}${l.reason ? ' · ' + esc(l.reason) : ''}${l.latency_ms != null ? ' · ' + esc(fmtNum(l.latency_ms)) + ' ms' : ''}${l.rtt_avg_ms != null ? ' · rtt ' + esc(fmtNum(l.rtt_avg_ms)) + ' ms, ' + esc(num(l.received)) + '/' + esc(num(l.sent)) : ''}</span>`;
      const c = f.coverage;
      const pct = (v) => (v == null ? esc(t('tg.nodata')) : esc(fmtNum(v)) + '%');
      return `<tr>
        <td>${esc(tt.name)}<br><span class="empty">${esc(t('tg.' + tt.group))}</span></td>
        <td class="ltr">${esc(tt.protocol)} ${esc(tt.host)}${tt.port ? ':' + esc(tt.port) : ''} · ${esc(f.family)}</td>
        <td>${res}</td>
        <td>${esc(f.last_success_ms ? I.fmtTime(new Date(f.last_success_ms).toISOString()) : t('ov.never'))}</td>
        <td>${pct(c.availability_pct)}<br><span class="empty ltr">${esc(num(c.successful_slots))}/${esc(num(c.known_slots))}</span></td>
        <td>${pct(c.coverage_pct)}<br><span class="empty ltr">${esc(num(c.known_slots))}/${esc(num(c.eligible_slots))}</span></td>
        <td class="actions">${f.family === tt.families.replace('both', 'v4') || tt.families !== 'both' ? `
          <button type="button" class="link-btn" data-act="${tt.enabled ? 'disable' : 'enable'}" data-id="${tt.id}">${esc(t(tt.enabled ? 'tg.disable' : 'tg.enable'))}</button>
          <button type="button" class="link-btn" data-act="remove" data-id="${tt.id}">${esc(t('tg.remove'))}</button>` : ''}</td>
      </tr>`;
    })).join('');
    el.innerHTML = `
      <h2>${esc(t('tg.title'))} <span class="empty">· ${esc(t('tg.window'))} ${esc(data ? data.range : '')}</span></h2>
      ${list.length ? `<div class="table-wrap"><table><thead><tr><th>${esc(t('tg.name'))}</th><th>${esc(t('tg.host'))}</th><th>${esc(t('tg.result'))}</th><th>${esc(t('tg.lastok'))}</th><th>${esc(t('tg.avail'))}</th><th>${esc(t('tg.cov'))}</th><th>${esc(t('tg.actions'))}</th></tr></thead><tbody>${rows}</tbody></table></div>` : `<p class="empty">${esc(t('tg.empty'))}</p>`}
      <details id="tg-add" ${formOpen ? 'open' : ''}><summary>${esc(t('tg.add'))}</summary>
        <form id="tg-form" class="form" novalidate>
          <label>${esc(t('tg.name'))}<input name="name" required maxlength="60"></label>
          <label>${esc(t('tg.group'))}<select name="group">${['domestic', 'international', 'custom'].map((g) => `<option value="${g}">${esc(t('tg.' + g))}</option>`).join('')}</select></label>
          <label>${esc(t('tg.protocol'))}<select name="protocol">${['https', 'http', 'tcp', 'dns', 'icmp'].map((p) => `<option value="${p}">${p.toUpperCase()}</option>`).join('')}</select></label>
          <label>${esc(t('tg.host'))}<input name="host" required dir="ltr" autocomplete="off" spellcheck="false"></label>
          <label>${esc(t('tg.port'))}<input name="port" inputmode="numeric" dir="ltr"></label>
          <label>${esc(t('tg.path'))}<input name="path" dir="ltr" placeholder="/"></label>
          <label>${esc(t('tg.expect'))}<input name="expect" dir="ltr"></label>
          <label>${esc(t('tg.families'))}<select name="families"><option value="v4">IPv4</option><option value="v6">IPv6</option><option value="both">${esc(t('tg.both'))}</option></select></label>
          <label>${esc(t('tg.interval'))}<input name="interval_s" value="60" inputmode="numeric" dir="ltr"></label>
          <label>${esc(t('tg.timeout'))}<input name="timeout_ms" value="5000" inputmode="numeric" dir="ltr"></label>
          <label class="check-row"><input type="checkbox" name="approved"> ${esc(t('tg.approve'))}</label>
          <p class="status" id="tg-status" role="status" aria-live="polite"></p>
          <div class="row"><button type="submit" class="primary">${esc(t('tg.save'))}</button></div>
        </form>
      </details>`;
    const det = $('#tg-add', el);
    det.addEventListener('toggle', () => { formOpen = det.open; });
    const form = $('#tg-form', el);
    let busy = false;
    form.addEventListener('submit', async (e) => {
      e.preventDefault();
      if (busy) return;
      busy = true;
      const fd = new FormData(form);
      const n = (k) => (fd.get(k) ? Number(fd.get(k)) : null);
      const s = (k) => ((fd.get(k) || '').toString().trim() || null);
      const body = {
        name: s('name') || '', group: fd.get('group'), protocol: fd.get('protocol'), host: s('host') || '',
        port: n('port'), path: s('path'), expect: s('expect'), families: fd.get('families'),
        interval_s: n('interval_s') || 0, timeout_ms: n('timeout_ms') || 0, approved: fd.get('approved') === 'on',
      };
      const r = await I.api('/api/v1/targets', { method: 'POST', body, csrf: I.csrf() });
      busy = false;
      if (r.status === 401) return I.onUnauthorized();
      if (r.status === 201) { formOpen = false; renderServer(); return; }
      const st = $('#tg-status', form);
      st.textContent = (r.data && (r.data.message || r.data.error)) || `HTTP ${r.status}`;
      st.className = 'status bad';
    });
    $$('[data-act]', el).forEach((b) => b.addEventListener('click', async () => {
      const id = b.dataset.id;
      if (b.dataset.act === 'remove' && !window.confirm(t('tg.confirmRemove'))) return;
      const path = b.dataset.act === 'remove' ? `/api/v1/targets/${id}` : `/api/v1/targets/${id}/${b.dataset.act}`;
      const r = await I.api(path, { method: b.dataset.act === 'remove' ? 'DELETE' : 'POST', body: {}, csrf: I.csrf() });
      if (r.status === 401) return I.onUnauthorized();
      renderServer();
    }));
  }

  function renderDiagnosis(el, dx) {
    const f = (dx && dx.findings) || [];
    el.innerHTML = `<h2>${esc(t('dx.title'))}</h2>
      ${f.length ? f.map((x) => `<div class="finding"><strong>${esc(x.summary)}</strong> <span class="badge">${esc(t('dx.confidence'))}: ${esc(t('conf.' + x.confidence))}</span>
        <p class="empty">${esc(t('dx.facts'))}:</p><ul>${x.facts.map((s) => `<li class="ltr">${esc(s)}</li>`).join('')}</ul>
        <p class="empty">${esc(t('dx.alt'))}: ${esc(x.alternatives.join(' '))}</p>
        <p>${esc(t('dx.next'))}: ${esc(x.next_check)}</p></div>`).join('') : `<p class="empty">${esc(t('dx.none'))}</p>`}
      <p class="empty">${esc(dx ? dx.inbound : '')}</p>`;
  }

  I.registerPage('server', renderServer);

  // ------------------------------------------------------------ overview
  I.registerOverview(async (host) => {
    const [srv, tg] = await Promise.all([I.api('/api/v1/server').then(handle), I.api('/api/v1/targets?range=1d').then(handle)]);
    if (!host || I.current() !== 'overview') return;
    const L = (srv && srv.latest) || [];
    const worstFs = L.filter((l) => l.kind === 'host.fs.used_pct' && l.value != null).sort((a, b) => b.value - a.value)[0];
    const counts = { ok: 0, failed: 0, unknown: 0 };
    let n = 0;
    for (const { target: tt, families } of (tg && tg.targets) || []) {
      if (!tt.enabled) continue;
      for (const f of families) { n += 1; const o = f.latest && f.fresh ? f.latest.outcome : 'unknown'; counts[o] = (counts[o] || 0) + 1; }
    }
    const recs = (srv && srv.capacity || []).filter((r) => r.severity === 'warning');
    host.innerHTML = `<div class="grid">
      <section class="panel"><h2>${esc(t('ov.pressure'))}</h2>
        <dl class="kv">
          <dt>${esc(t('srv.cpu'))}</dt><dd>${valueOrReason(by(L, 'host.cpu.util', 'cpu'))}</dd>
          <dt>${esc(t('srv.mem'))}</dt><dd>${valueOrReason(by(L, 'host.mem.available_pct'))} ${esc(t('srv.available'))}</dd>
          <dt>${esc(t('srv.fs'))}</dt><dd>${worstFs ? `<span class="ltr">${esc(worstFs.subject)}</span> ${valueOrReason(worstFs)}` : '-'}</dd>
        </dl>
        <p>${recs.length ? `<a href="#server" data-go="server">${esc(num(recs.length))} ${esc(t('ov.recs'))}</a>` : `<span class="empty">${esc(t('srv.noCapacity'))}</span>`}</p>
      </section>
      <section class="panel"><h2>${esc(t('ov.reach'))}</h2>
        ${n ? `<div class="metric">${esc(t('ov.checks', { ok: num(counts.ok), failed: num(counts.failed), unknown: num(counts.unknown) }))}</div><p><a href="#server" data-go="server">${esc(t('srv.title'))}</a></p>`
            : `<p class="empty">${esc(t('tg.empty'))}</p><p><a href="#server" data-go="server">${esc(t('ov.addFirst'))}</a></p>`}
      </section></div>`;
    $$('[data-go]', host).forEach((a) => a.addEventListener('click', (e) => {
      e.preventDefault();
      const nav = $(`#nav a[data-page="${a.dataset.go}"]`);
      if (nav) nav.click();
    }));
  });
})();
