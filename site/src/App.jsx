import AppShot from "./components/AppShot.jsx";
import { Cta, Footer } from "./components/Closing.jsx";
import Compare from "./components/Compare.jsx";
import Faq from "./components/Faq.jsx";
import Features from "./components/Features.jsx";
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
      <Header release={release} />
      <main id="top">
        <Hero release={release} />
        <Strip />
        <Features />
        <HowItWorks />
        <AppShot />
        <Compare />
        <Privacy />
        <Faq />
        <Cta release={release} />
      </main>
      <Footer />
    </>
  );
}
