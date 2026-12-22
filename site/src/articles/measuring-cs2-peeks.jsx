import { Ext, G, T } from "./parts.jsx";

export default {
  slug: "measuring-cs2-peeks",
  title: "62 CS2 Kills Measured: Speed, Aim and Reaction Time",
  h1: "We measured 62 kills in one CS2 demo",
  description:
    "Speed at the shot, stopping time, crosshair placement and reaction time for every gun kill in one CS2 demo, and why almost half of the reaction times can't be trusted.",
  card: "Speed, stopping time, aim and reaction in one match, and why nearly half the reaction times are nonsense.",
  published: "2026-12-22",
  updated: "2026-12-22",
  intro: (
    <>
      <p className="lead">
        CS Clipper has to decide which kills are worth a clip, so it measures them. Here is what it finds in one public
        Mirage demo: 9 rounds, 64 kills, 62 of them with a gun.
      </p>
      <p>
        One demo is a tiny sample. Don't read these as averages for CS2. In this one, 43 killers were slow enough for an
        AK to be accurate, the median stop took 47 ms, and nearly half the reaction times were useless.
      </p>
    </>
  ),
  sections: [
    {
      id: "still",
      h: "Two in three killers were slow enough to shoot straight",
      body: (
        <>
          <p>
            A rifle only shoots straight when you're nearly still. We draw the line at 34% of the gun's top speed. For
            an AK that is about 73 units a second.
          </p>
          <T
            label="Speed at the first shot"
            head={["Speed at the first shot", "Kills"]}
            rows={[
              ["Standing still", "17"],
              ["Moving, up to 73 units a second", "26"],
              ["Faster than 73", "19"],
            ]}
          />
          <p>
            So 43 of 62 were slow enough for an AK to be accurate. The other 19 include pistols and SMGs, which forgive
            more, and some plain luck.
          </p>
        </>
      ),
    },
    {
      id: "stop",
      h: "The median stop takes three ticks",
      body: (
        <>
          <p>
            In 36 of the kills the shooter came down from speed just before firing, and we could time it. The median was
            47 milliseconds and the slowest 94. To see what that means, we worked out both ways of stopping from CS2's
            own movement settings (friction 5.2, acceleration 5.5, stop speed 80). From where our clock starts, three
            quarters of an AK's top speed, letting go of the key takes about 156 ms. Pressing the opposite key takes
            about 63.
          </p>
          <p>
            So nearly everyone who stopped to shoot counter strafed. In this match it doesn't separate the players, so
            it earns only part of the movement score in our ranking.
          </p>
          <p>
            A CS2 demo records 64 ticks a second, or one every 15.6 ms. A stop of 47 ms is three ticks, 63 is four, and
            nothing can be measured in between.
          </p>
        </>
      ),
    },
    {
      id: "aim",
      h: "The crosshair was already there",
      body: (
        <>
          <p>
            We also measure the angle between the crosshair and the victim's head at the moment the victim comes into
            view. In 30 of 62 kills it was under two degrees. In 42 it was under five. For 14 kills the demo never shows
            that moment, so we took the angle a quarter of a second before the first shot.
          </p>
          <p>
            19 kills took a single bullet, and 13 of those were headshots. At the other end, in 23 the killer fired five
            bullets or more.
          </p>
        </>
      ),
    },
    {
      id: "reaction",
      h: "Reaction time is where it falls apart",
      body: (
        <>
          <p>
            A demo has no field for when a player saw an enemy. The closest thing is the flag the server uses to decide
            whether an enemy shows on your radar. We count from the moment that flag flips to the first shot. It worked
            for 38 kills:
          </p>
          <T
            label="Measured reaction times"
            head={["Measured reaction", "Kills"]}
            rows={[
              ["0 ms", "7"],
              ["Up to 119 ms", "10"],
              ["120 to 199 ms", "6"],
              ["200 to 299 ms", "10"],
              ["300 to 399 ms", "2"],
              ["400 ms or more", "3"],
            ]}
          />
          <p>
            Nobody reacts in zero milliseconds. The flag lags behind what the player saw, or they heard the enemy, or
            they were already firing into the smoke. That spoils 17 of the 38. Our first version believed all of them,
            and kills with a 16 ms "reaction" went straight to the top of the list.
          </p>
          <p>
            Now anything under 120 ms counts as unknown and scores neither good nor bad. The limit of 120 is a guess
            from this demo. The 21 that are left have a median of 250 ms, which at least looks like a human.
          </p>
          <p>If a program shows you a reaction time, check what it counts from.</p>
        </>
      ),
    },
    {
      id: "score",
      h: "What we do with it",
      body: (
        <>
          <p>
            Each kill gets four marks: movement 35%, reaction 25%, aim 20% and finish 20%, where one bullet to the head
            is the best finish. The top kill of this demo got 93: an AK swing at full speed, stopped in 63 ms, crosshair
            0.1 degrees off, 297 ms, one bullet.
          </p>
          <p>
            Multikills and clutches are ranked in the same list by other rules, and all of it is in the{" "}
            <Ext href="https://github.com/Ozcanserifoglu/cs2-highlight-clipper#how-a-peek-is-scored">readme</Ext>. If
            you think the weights are wrong, they sit in a settings file.
          </p>
          <p>
            To try it on your own match, <G to="cs2-demo-folder">download the demo</G> and drop it on{" "}
            <a href="/">CS Clipper</a>.
          </p>
        </>
      ),
    },
  ],
  related: ["cs2-demo-commands", "cs2-demo-folder", "cs2-demo-to-mp4"],
  sources: [
    ["How CS Clipper scores a kill", "https://github.com/Ozcanserifoglu/cs2-highlight-clipper#how-a-peek-is-scored"],
  ],
};
