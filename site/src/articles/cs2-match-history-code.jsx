import { Cmd, Ext, G, T } from "./parts.jsx";

const STEAM = "https://help.steampowered.com/en/wizard/HelpWithGameIssue/?appid=730&issueid=128";

export default {
  slug: "cs2-match-history-code",
  title: "CS2 Match History Authentication Code and Share Codes",
  h1: "The CS2 match history authentication code, and match share codes",
  description:
    "Where to create your CS2 match history authentication code, what a site can and can't do with it, how to revoke it, and how match share codes work.",
  card: "Where to get the code sites ask for, what it lets them see, and how to take it back.",
  published: "2026-12-22",
  updated: "2026-12-22",
  og: "CS2 match history code and share codes",
  intro: (
    <>
      <p className="lead">
        Create the code on Steam's own help page:{" "}
        <Ext href={STEAM}>help.steampowered.com, Counter-Strike 2, match history</Ext>. Sign in, find Access to Your
        Match History and press Create Authentication Code.
      </p>
      <p>
        It looks like <code>AAAA-AAAAA-AAAA</code>. The same page shows your most recent match token, which sites also
        call a share code. Tools usually want both.
      </p>
    </>
  ),
  sections: [
    {
      id: "what",
      h: "What a site can do with it",
      body: (
        <>
          <p>
            Valve's service answers one question: given this player's authentication code and one share code, what is
            the share code of their next match? A tool keeps asking until there is no newer match. That's how a program
            notices that you've played.
          </p>
          <p>
            With a share code the tool can fetch that match's demo, and a demo shows all ten players. The authentication
            code is not a password. Valve's documentation lists nothing about signing in, trading or changing your
            account with it.
          </p>
          <p>
            Valve also says it doesn't check or endorse the sites that ask for these codes. So give yours to tools you
            trust, and only type it on a page you opened yourself. No tool needs your Steam password for this.
          </p>
        </>
      ),
    },
    {
      id: "revoke",
      h: "Revoke it",
      body: (
        <p>
          Go back to <Ext href={STEAM}>the same Steam page</Ext> and revoke the code there. The tools that hold it stop
          finding new matches. Deleting your account on a stats site doesn't revoke it. You can make a new code whenever
          you like.
        </p>
      ),
    },
    {
      id: "share",
      h: "Match share codes",
      body: (
        <>
          <p>
            A share code points at one match: <code>CSGO-</code> and then five groups of five characters. CS2 kept the
            old prefix. Copy it from Watch, Your Matches, by picking the match and choosing copy match sharing code.
          </p>
          <p>To open somebody else's code, paste this in the CS2 console with their code at the end:</p>
          <Cmd>csgo_download_match CSGO-xxxxx-xxxxx-xxxxx-xxxxx-xxxxx</Cmd>

          <p>
            The code is only a pointer. Once Valve has deleted the demo, it opens nothing. FACEIT matches have no share
            code at all. A crosshair code looks similar and is a different thing.
          </p>
        </>
      ),
    },
    {
      id: "trouble",
      h: "A tool says your code is wrong",
      body: (
        <>
          <p>Steam answers with a number, and not every tool explains it:</p>
          <T
            label="Steam replies"
            head={["Steam says", "Meaning", "Fix"]}
            rows={[
              [
                "403",
                "The authentication code is wrong or was revoked, or it belongs to another Steam account",
                "Check which account your browser is signed in to, then copy the code again",
              ],
              ["412", "The share code isn't one of this player's matches", "Copy the newest one from the Steam page"],
              ["202", "No newer match", "Nothing. Play one"],
              [
                "429 or 503",
                "Too many requests. For 503 also: too many tries with a wrong code",
                "Check the code, then wait a while",
              ],
            ]}
          />
          <p>
            If you have two Steam accounts, check that first. The code has to come from the account you play on, and
            your browser may be signed in to the other one.
          </p>
          <p>
            The chain starts from the share code you give and only moves forward. Matches older than that one won't show
            up.
          </p>
        </>
      ),
    },
    {
      id: "clipper",
      h: "How CS Clipper uses it",
      body: (
        <p>
          <a href="/">CS Clipper</a> asks for a Steam sign in, for your SteamID, and for this code. It looks up your
          latest match by itself, so you can leave the share code empty. Without a CS Clipper
          account the app forgets the code when you close it; with one it is stored in a file on your PC and, encrypted,
          in your account. It goes to Steam through a small server of ours that holds the Web API key; that server keeps
          nothing and{" "}
          <Ext href="https://github.com/Ozcanserifoglu/cs2-highlight-clipper/tree/main/relay">its source is public</Ext>
          . If you'd rather not share a code with anyone, <G to="cs2-demo-folder">download the demo yourself</G> and
          drop it on the window.
        </p>
      ),
    },
  ],
  related: ["cs2-demo-folder", "how-to-clip-cs2", "faceit-demo-crash"],
  sources: [
    [
      "Access Match History (Valve Developer Community)",
      "https://developer.valvesoftware.com/wiki/Counter-Strike:_Global_Offensive_Access_Match_History",
    ],
  ],
};
