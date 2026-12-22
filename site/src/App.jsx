import { Cta, Footer } from "./components/Closing.jsx";
import Compare from "./components/Compare.jsx";
import Faq from "./components/Faq.jsx";
import Features from "./components/Features.jsx";
import GuideLinks from "./components/GuideLinks.jsx";
import Header from "./components/Header.jsx";
import Hero from "./components/Hero.jsx";
import HowItWorks from "./components/HowItWorks.jsx";
import Privacy from "./components/Privacy.jsx";
import Strip from "./components/Strip.jsx";
import { useLatestRelease } from "./release.js";

export default function App() {
  const release = useLatestRelease();
  return (
    <>
      <Header release={release} home />
      <main id="top">
        <Hero release={release} />
        <Strip />
        <Features />
        <HowItWorks />
        <Compare />
        <Privacy />
        <Faq />
        <GuideLinks />
        <Cta release={release} />
      </main>
      <Footer />
    </>
  );
}
