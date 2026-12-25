/** Mail a sign in code. "full" means Resend's quota is used up. */
export async function sendCode(env, email, code) {
  try {
    const r = await fetch("https://api.resend.com/emails", {
      method: "POST",
      headers: { Authorization: `Bearer ${env.RESEND_API_KEY}`, "Content-Type": "application/json" },
      body: JSON.stringify({
        from: "CS Clipper <account@csclipper.com>",
        to: [email],
        subject: "Your CS Clipper code",
        text: `Your CS Clipper code is ${code}.\n\nIt works for 10 minutes. If you did not ask for it, you can ignore this e-mail.\n`,
      }),
      signal: AbortSignal.timeout(10_000),
    });
    if (r.ok) return "ok";
    // Only the status: Resend's text can name the address.
    console.error(`mail not sent, status ${r.status}`);
    return r.status === 429 ? "full" : "failed";
  } catch {
    console.error("mail not sent, no answer");
    return "failed";
  }
}
