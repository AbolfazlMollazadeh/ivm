// Sign in through the real form, shared by the browser suites. The form stays
// hidden until api/v1/session has answered; Playwright's focus() does not wait
// for that, and keys typed before it go nowhere.
export async function formReady(p) {
  await p.waitForSelector('#login-view:not([hidden]) #pin-input:not([readonly])', { state: 'visible' });
}
export async function signIn(p, base, code = '01258947') {
  const answers = [];
  const note = (r) => { if (r.url().endsWith('/api/v1/auth/login')) answers.push(r.status()); };
  p.on('response', note);
  await formReady(p);
  await p.focus('#pin-input');
  await p.keyboard.type(code, { delay: 15 });
  try {
    await p.waitForURL(base + '/', { timeout: 10000 });
  } catch (e) {
    const s = await p.evaluate(() => ({ phase: document.getElementById('login-view')?.dataset.phase, status: document.getElementById('pin-status')?.textContent, typed: document.getElementById('pin-input')?.value.length })).catch(() => null);
    throw new Error(`sign-in did not reach ${base}/: at ${p.url()}, sign-in answers [${answers}], form ${JSON.stringify(s)}`, { cause: e });
  } finally {
    p.off('response', note);
  }
}
