import { Cmd, Ext, G, T } from "./parts.jsx";

const Frame = ({ label, children }) => (
  <svg viewBox="0 0 101 180" role="img" aria-label={label}>
    {children}
  </svg>
);
const Cross = ({ y }) => <path d={`M50.5 ${y - 9}v6m0 6v6m-9-9h6m6 0h6`} className="d-cross" />;
const Label = ({ y, children }) => (
  <text x="8" y={y} className="d-label">
    {children}
  </text>
);

export default {
  slug: "vertical-cs2-clips",
  title: "CS2 Clips for TikTok, Shorts and Reels: Go Vertical",
  h1: "Making CS2 clips vertical for TikTok, Shorts and Reels",
  description:
    "Turn a 16:9 CS2 clip into 1080x1920 without losing the fight: three layouts with tested ffmpeg commands, the platforms' size limits, and where apps cover the picture.",
  card: "Three layouts, the ffmpeg command for each, and the parts of the screen the apps cover.",
  published: "2026-12-22",
  updated: "2026-12-22",
  intro: (
    <>
      <p className="lead">
        Make one file: 1080x1920, 60 fps, H.264 in an MP4, shorter than a minute. It fits TikTok, YouTube Shorts and
        Instagram Reels. What's left to decide is how to squeeze a wide game into a tall frame.
      </p>
      <p>
        We ran every command below on 1080p test video with ffmpeg 6.1 and checked the size that came out.{" "}
        <Ext href="https://ffmpeg.org/download.html">ffmpeg</Ext> is free and runs from a terminal. Replace{" "}
        <code>clip.mp4</code> with your own file.
      </p>
    </>
  ),
  sections: [
    {
      id: "layouts",
      h: "Three layouts",
      body: (
        <>
          <div className="layouts">
            <figure>
              <Frame label="Centre crop: the middle of the picture fills the frame">
                <rect width="101" height="180" rx="8" className="d-killer" />
                <Cross y={90} />
                <Label y={170}>Middle third</Label>
              </Frame>
              <figcaption>Crop</figcaption>
            </figure>
            <figure>
              <Frame label="Two views stacked: killer on top, victim below">
                <rect width="101" height="88" rx="8" className="d-killer" />
                <rect y="92" width="101" height="88" rx="8" className="d-victim" />
                <Cross y={44} />
                <Cross y={136} />
                <Label y={80}>Killer</Label>
                <Label y={172}>Victim</Label>
              </Frame>
              <figcaption>Stack</figcaption>
            </figure>
            <figure>
              <Frame label="Whole picture in the middle over a blurred copy">
                <rect width="101" height="180" rx="8" className="d-victim" opacity=".55" />
                <rect y="61" width="101" height="57" className="d-killer" />
                <Cross y={89} />
                <Label y={170}>Blurred copy</Label>
              </Frame>
              <figcaption>Blur</figcaption>
            </figure>
          </div>
          <p>
            Crop is the best default for one kill. You see the crosshair and the enemy, big. Stack is for duels you have
            from both sides. Blur keeps the whole picture, but on a phone the players get very small, so save it for
            plays where the map matters.
          </p>
        </>
      ),
    },
    {
      id: "crop",
      h: "Crop to the middle",
      body: (
        <>
          <Cmd>
            ffmpeg -i clip.mp4 -vf "crop=ih*9/16:ih,scale=1080:1920:flags=lanczos,setsar=1" -c:v libx264 -crf 18 -preset
            slow -pix_fmt yuv420p -movflags +faststart vertical.mp4
          </Cmd>
          <p>
            From a 1080p recording this keeps a strip 608 pixels wide and stretches it to 1080, so it gets a bit soft.
            Recording at 1440p helps. If the action sits to the right, replace the crop part with this:{" "}
            <code>crop=ih*9/16:ih:(iw-ow)/2+120:0</code> moves the window 120 pixels.
          </p>
          <p>
            You lose the kill feed, which lives in the top right corner. To keep it, cut it out and lay it back on top.
            Where it sits depends on your HUD size, so take a screenshot, measure the box and put its width, height, x
            and y where it says <code>470:200:1440:60</code>:
          </p>
          <Cmd>
            ffmpeg -i clip.mp4 -filter_complex
            "[0:v]split=2[main][feed];[main]crop=ih*9/16:ih,scale=1080:1920:flags=lanczos[m];[feed]crop=470:200:1440:60,scale=940:-2[k];[m][k]overlay=(W-w)/2:290,setsar=1[v]"
            -map "[v]" -map "0:a?" -c:v libx264 -crf 18 -pix_fmt yuv420p -c:a aac -movflags +faststart vertical.mp4
          </Cmd>
        </>
      ),
    },
    {
      id: "stack",
      h: "Stack killer and victim",
      body: (
        <>
          <p>Record the same moment twice from the demo, once from each player, starting on the same tick. Then:</p>
          <Cmd>
            ffmpeg -i killer.mp4 -i victim.mp4 -filter_complex
            "[0:v]crop=1216:1080,scale=1080:960,setsar=1[a];[1:v]crop=1216:1080,scale=1080:960,setsar=1[b];[a][b]vstack=inputs=2:shortest=1[v]"
            -map "[v]" -c:v libx264 -crf 18 -pix_fmt yuv420p -movflags +faststart vertical.mp4
          </Cmd>
          <p>
            The numbers fit 1080p sources, and this command leaves the sound out. Put the view that matters on top,
            because the apps cover the lower part. <a href="/">CS Clipper</a> is built to make this layout by itself.
            When a kill is good enough to film from both sides, it lines the two views up by tick and writes the
            player's name, the moment and the score on them. Other kills get the blur layout. The sound comes from
            the killer's side.
          </p>
        </>
      ),
    },
    {
      id: "blur",
      h: "Whole picture over a blur",
      body: (
        <Cmd>
          ffmpeg -i clip.mp4 -filter_complex
          "[0:v]split=2[bg][fg];[bg]scale=1080:1920:force_original_aspect_ratio=increase,crop=1080:1920,gblur=sigma=30[b];[fg]scale=1080:-2[f];[b][f]overlay=(W-w)/2:(H-h)/2,setsar=1[v]"
          -map "[v]" -map "0:a?" -c:v libx264 -crf 18 -pix_fmt yuv420p -c:a aac -movflags +faststart vertical.mp4
        </Cmd>
      ),
    },
    {
      id: "limits",
      h: "Length, size and the covered parts",
      body: (
        <>
          <T
            label="Platform limits"
            head={["", "YouTube Shorts", "TikTok", "Instagram Reels"]}
            rows={[
              ["Shape", "Square or tall", "9:16 advised for ads", "9:16"],
              [
                "Length",
                "Up to 3 minutes",
                "3 minutes for every account, up to 10 for some, through its upload API",
                "3 minutes or less is what Instagram recommends for reaching new people",
              ],
              [
                "Picture",
                "1080x1920 advised for vertical ads",
                "360 to 4096 pixels a side",
                "1440x2560 in the ad guide; its creator FAQ says to upload the highest you have",
              ],
              ["Frame rate", "Upload what you recorded, 60 is fine", "23 to 60", "Not stated where we could read it"],
            ]}
          />
          <p>
            The apps draw their buttons, name and caption over your video. Meta's guide for Reels ads asks you to keep
            the top 14%, the bottom 35% and 6% on each side free. On a 1080x1920 frame that leaves a box from about 270
            to 1250 pixels down. A crosshair in the middle, at 960, is inside it. Text at the bottom is not.
          </p>
          <p>
            Stay under a minute because of music too: YouTube blocks a longer Short worldwide if any song in it has an
            active copyright claim. <G to="cs2-montage">The montage guide</G> has more on music.
          </p>
        </>
      ),
    },
    {
      id: "opening",
      h: "Start late",
      body: (
        <p>
          Open on the fight. We keep about two seconds of running before the first shot, enough to show where you are.
          To cut and crop in one go, put <code>-ss 3.5</code> in front of <code>-i</code> and <code>-t 12</code> after
          the file name in the crop command, which keeps twelve seconds starting at 3.5.
        </p>
      ),
    },
  ],
  related: ["cs2-demo-to-mp4", "cs2-montage", "how-to-clip-cs2"],
  sources: [
    ["Shorts length and claims (YouTube)", "https://support.google.com/youtube/answer/15424877?hl=en"],
    ["Recommended upload settings (YouTube)", "https://support.google.com/youtube/answer/1722171?hl=en"],
    ["Vertical video ads (Google Ads)", "https://support.google.com/google-ads/answer/13547298?hl=en"],
    ["Video ad specifications (TikTok)", "https://ads.tiktok.com/help/article/video-ads-specifications?lang=en"],
    [
      "Media rules for posting (TikTok for Developers)",
      "https://developers.tiktok.com/docs/en/content-posting-api-media-transfer-guide",
    ],
    ["Reels ad specifications (Meta)", "https://www.facebook.com/business/ads-guide/update/video/instagram-reels"],
    ["Instagram creators FAQ", "https://creators.instagram.com/faq?locale=en_US"],
  ],
};
