import EidSection from "@/components/eid-section";

export default function Home() {
  return (
    <main>
      <h1>ProjectX eID</h1>
      <p className="muted">
        Steek je Belgische eID in de kaartlezer. Geen lezer bij de hand? Open <a href="/?mock=1">/?mock=1</a> voor een
        virtuele kaart. Het eID-programma voor Windows vind je op <a href="/download">/download</a>.
      </p>
      <EidSection />
    </main>
  );
}
