"use client";

import { useState } from "react";
import { useEid } from "@dafkedd/eid/react";
import { PHASE_TEXT, SETUP_URL, needsInstall, toEidView } from "@/lib/eid-view";

function Status() {
  const eid = useEid();
  const phase = PHASE_TEXT[eid.phase];
  return (
    <section className="panel" aria-live="polite">
      <div className="row">
        <span className="badge" data-tone={phase.tone}>{eid.phase}</span>
        <span>{phase.text}</span>
      </div>
      {needsInstall(eid.phase) && (
        <p className="install">
          <a className="button" href={SETUP_URL} download>
            {eid.phase === "bridge-outdated" ? "eID-programma bijwerken" : "eID-programma installeren"}
          </a>
          <span className="muted small">
            Windows · geen beheerdersrechten nodig · start daarna vanzelf · <a href="/download">releasenotes</a>
          </span>
        </p>
      )}
      {eid.error && (
        <p className="muted">
          Fout <code>{eid.error.code}</code>: {eid.error.message}
        </p>
      )}
      <p className="muted small">
        Programma: {eid.bridge ? `dafke-eid ${eid.bridge.version}` : "niet gevonden"} · Lezers:{" "}
        {eid.readers.length === 0 ? "geen" : eid.readers.map((r) => `${r.name}${r.cardPresent ? " (kaart)" : ""}`).join(", ")}
      </p>
      <div className="row">
        <button onClick={() => void eid.read()} disabled={eid.phase === "reading"}>Opnieuw lezen</button>
        <button className="secondary" onClick={() => eid.clear()}>Wissen</button>
      </div>
    </section>
  );
}

function Card() {
  const { card } = useEid();
  const [reveal, setReveal] = useState(false);
  if (!card) return null;
  const view = toEidView(card, reveal);
  return (
    <section className="panel card">
      {view.photo && <img className="photo" src={view.photo} alt="Pasfoto" width={140} height={200} />}
      <div className="details">
        <h2>{view.name}</h2>
        <dl>
          {view.rows.map((row) => (
            <div key={row.label}>
              <dt>{row.label}</dt>
              <dd>{row.value}</dd>
            </div>
          ))}
        </dl>
        <button className="secondary" onClick={() => setReveal((r) => !r)}>
          {reveal ? "Afschermen" : "Toon alles"}
        </button>
      </div>
    </section>
  );
}

/** Status van lezer en kaart, en de gelezen gegevens. Moet binnen <ProjectEidProvider>. */
export function EidReaderPanel() {
  return (
    <>
      <Status />
      <Card />
    </>
  );
}
