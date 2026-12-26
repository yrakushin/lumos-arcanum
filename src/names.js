const NAME_RE = /^[A-Za-z0-9._:-]{1,80}$/;

export function assertName(name) {
  if (typeof name !== "string" || !NAME_RE.test(name)) {
    throw new Error("Secret names may use letters, numbers, dot, underscore, colon, and hyphen.");
  }
  return name;
}

export function loginName(site, label) {
  const host = normalizeSite(site);
  if (!host) throw new Error("A site is required for a saved login.");
  if (label) return assertName(`site:${host}:${label}`);
  return assertName(`site:${host}`);
}

export function normalizeSite(site) {
  if (!site || typeof site !== "string") return "";
  try {
    const url = site.includes("://") ? new URL(site) : new URL(`https://${site}`);
    return url.hostname.toLowerCase();
  } catch {
    return site.replace(/^https?:\/\//, "").split("/")[0].toLowerCase();
  }
}

export function envKeyFromName(name) {
  return name.replace(/[^A-Za-z0-9]+/g, "_").replace(/^_+|_+$/g, "").toUpperCase() || "SECRET";
}
