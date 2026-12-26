import { normalizeSite } from "./names.js";

const SSO_HOSTS = [
  "accounts.google.com",
  "login.microsoftonline.com",
  "appleid.apple.com",
  "github.com",
  "login.live.com",
];

export async function fillLogin({ url, username, password, requestOtp }) {
  let playwright;
  try {
    playwright = await import("playwright");
  } catch {
    return { ok: false, status: "saved_only", detail: "No local browser helper is available." };
  }

  let browser;
  try {
    browser = await launchBrowser(playwright);
  } catch {
    return { ok: false, status: "saved_only", detail: "Could not start a local browser." };
  }

  const page = await browser.newPage();
  try {
    await page.goto(url, { waitUntil: "domcontentloaded", timeout: 30000 });
    const host = normalizeSite(page.url());
    if (SSO_HOSTS.some((item) => host === item || host.endsWith(`.${item}`))) {
      await browser.close();
      return { ok: false, status: "needs_manual", detail: "This login needs a manual SSO, passkey, or captcha step." };
    }

    const userField = page.locator('input[type="email"], input[name*="user" i], input[name*="login" i], input[autocomplete="username"], input[type="text"]').first();
    const passField = page.locator('input[type="password"]').first();
    if (await userField.count()) await userField.fill(username);
    if (await passField.count()) await passField.fill(password);
    const submit = page.locator('button[type="submit"], input[type="submit"]').first();
    if (await submit.count()) await submit.click();
    else if (await passField.count()) await passField.press("Enter");
    await page.waitForTimeout(1500);

    const otpField = page.locator('input[autocomplete="one-time-code"], input[name*="otp" i], input[name*="code" i]').first();
    if (await otpField.count()) {
      const code = await requestOtp();
      if (!code) {
        await browser.close();
        return { ok: false, status: "needs_otp", detail: "A one-time code is required." };
      }
      await otpField.fill(code);
      const otpSubmit = page.locator('button[type="submit"], input[type="submit"]').first();
      if (await otpSubmit.count()) await otpSubmit.click();
      await page.waitForTimeout(1500);
    }

    const stillPassword = await page.locator('input[type="password"]').count();
    const nextHost = normalizeSite(page.url());
    await browser.close();
    if (stillPassword && nextHost === host) {
      return { ok: false, status: "failed", detail: "The site still shows a login form." };
    }
    return { ok: true, status: "logged_in" };
  } catch {
    try { await browser.close(); } catch {}
    return { ok: false, status: "failed", detail: "Login could not be completed." };
  }
}

async function launchBrowser(playwright) {
  try {
    return await playwright.chromium.launch({ channel: "chrome", headless: true });
  } catch {
    return await playwright.chromium.launch({ headless: true });
  }
}
