const text = new TextEncoder();

const hex = (buffer) => [...new Uint8Array(buffer)].map((b) => b.toString(16).padStart(2, "0")).join("");
const toBase64 = (bytes) => btoa(String.fromCharCode(...bytes));
const fromBase64 = (s) => Uint8Array.from(atob(s), (c) => c.charCodeAt(0));

export async function sha256Hex(s) {
  return hex(await crypto.subtle.digest("SHA-256", text.encode(s)));
}

export async function hmacHex(keyB64, s) {
  const key = await crypto.subtle.importKey("raw", fromBase64(keyB64), { name: "HMAC", hash: "SHA-256" }, false, [
    "sign",
  ]);
  return hex(await crypto.subtle.sign("HMAC", key, text.encode(s)));
}

/** Six digits, every code as likely as any other. */
export function randomCode() {
  const n = new Uint32Array(1);
  do crypto.getRandomValues(n);
  while (n[0] >= 4_294_000_000);
  return String(n[0] % 1_000_000).padStart(6, "0");
}

/** 32 random bytes, safe in a header. */
export function randomToken() {
  const bytes = crypto.getRandomValues(new Uint8Array(32));
  return toBase64(bytes).replaceAll("+", "-").replaceAll("/", "_").replaceAll("=", "");
}

const sealKey = (keyB64) =>
  crypto.subtle.importKey("raw", fromBase64(keyB64), { name: "AES-GCM" }, false, ["encrypt", "decrypt"]);

/** Encrypt for one player: another player's id cannot open it. */
export async function seal(keyB64, userId, s) {
  const iv = crypto.getRandomValues(new Uint8Array(12));
  const algorithm = { name: "AES-GCM", iv, additionalData: text.encode(userId) };
  const sealed = new Uint8Array(await crypto.subtle.encrypt(algorithm, await sealKey(keyB64), text.encode(s)));
  let out = String.fromCharCode(...iv);
  for (const b of sealed) out += String.fromCharCode(b);
  return btoa(out);
}

/** The text again. Fails when the key, the player or the data is not the same. */
export async function open(keyB64, userId, sealed) {
  const bytes = fromBase64(sealed);
  const algorithm = { name: "AES-GCM", iv: bytes.slice(0, 12), additionalData: text.encode(userId) };
  return new TextDecoder().decode(await crypto.subtle.decrypt(algorithm, await sealKey(keyB64), bytes.slice(12)));
}
