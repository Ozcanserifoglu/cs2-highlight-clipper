const mono = "Consolas,Menlo,'Courier New',monospace";
const sans = "'Segoe UI',Roboto,Helvetica,Arial,sans-serif";

/** The designed mail. Tables and inline styles, because mail programs drop the rest. */
const page = (code) => `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<meta name="color-scheme" content="light">
<title>Your CS Clipper code</title>
</head>
<body style="margin:0;padding:0;background:#f3e6cf">
<div style="display:none;max-height:0;overflow:hidden">Use it to sign in. It works for 10 minutes.</div>
<table role="presentation" width="100%" cellpadding="0" cellspacing="0" bgcolor="#f3e6cf">
<tr><td align="center" style="padding:32px 16px">
<table role="presentation" width="100%" cellpadding="0" cellspacing="0" style="max-width:520px">
<tr><td bgcolor="#17120e" style="padding:20px 32px;border-radius:12px 12px 0 0">
<table role="presentation" cellpadding="0" cellspacing="0"><tr>
<td><img src="https://csclipper.com/icon-192.png" width="40" height="40" alt="" style="display:block;border:0"></td>
<td style="padding-left:12px;font:700 20px/40px ${sans};color:#f1e4cc">CS Clipper</td>
</tr></table>
</td></tr>
<tr><td bgcolor="#fffaf1" style="padding:32px;font:16px/1.6 ${sans};color:#2a1a10">
<h1 style="margin:0 0 8px;font:700 24px/1.3 ${sans};color:#2a1a10">Your sign in code</h1>
<p style="margin:0 0 24px">Type this code in CS Clipper to sign in.</p>
<table role="presentation" width="100%" cellpadding="0" cellspacing="0"><tr>
<td align="center" bgcolor="#f3e6cf" style="padding:20px 8px;border:1px solid #d8bf97;border-radius:10px;font:700 36px/1.2 ${mono};letter-spacing:8px;color:#9a3c15">${code}</td>
</tr></table>
<p style="margin:24px 0 0">It works for 10 minutes and only once. Never share it: we will not ask you for it.</p>
<p style="margin:16px 0 0;font-size:14px;color:#6b5140">If you did not ask for this code, you can ignore this e-mail. Nobody can sign in without it.</p>
</td></tr>
<tr><td bgcolor="#e9d3ad" style="padding:18px 32px;border-radius:0 0 12px 12px;font:13px/1.6 ${sans};color:#5d4535">
<a href="https://csclipper.com" style="color:#9a3c15;font-weight:700">csclipper.com</a> &nbsp;·&nbsp; <a href="https://csclipper.com/#privacy" style="color:#9a3c15">Privacy</a><br>
Sent because this address was typed in the CS Clipper app. Not affiliated with Valve.
</td></tr>
</table>
</td></tr>
</table>
</body>
</html>
`;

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
        html: page(code),
        text: `Your CS Clipper code is ${code}.\n\nIt works for 10 minutes and only once. Never share it: we will not ask you for it.\n\nIf you did not ask for it, you can ignore this e-mail.\n\nCS Clipper, https://csclipper.com\n`,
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
