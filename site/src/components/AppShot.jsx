export default function AppShot() {
  return (
    <section className="band shot">
      <div className="wrap">
        <h2>The app</h2>
        <p>
          Drop a demo on the window and a full match is ranked in a second or two. Pick a player on the left, read why a moment
          scored what it did on the right.
        </p>
        <div className="frame">
          <img
            src="./screenshot.png"
            width="1360"
            height="860"
            loading="lazy"
            alt="cs2clip with a Mirage demo open: players on the left, ranked moments in the middle, score details on the right"
          />
        </div>
      </div>
    </section>
  );
}
