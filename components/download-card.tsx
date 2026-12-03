"use client";

import { useEffect, useState } from "react";
import { DOWNLOAD_TEXT, LANGS, formatNoteDate, pickLang, type Lang } from "@/lib/download-text";
import type { ReleaseNote } from "@/lib/releasenotes";

export interface DownloadCardProps {
  version: string;
  url: string;
  fileName: string;
  /** Al opgemaakt, bv. "4,2 MB". */
  size?: string;
  sha256?: string;
  notes: ReleaseNote[];
}

function Logo() {
  return (
    <svg className="dl-logo" viewBox="0 0 48 48" width="56" height="56" aria-hidden="true">
      <rect x="4" y="10" width="40" height="28" rx="5" fill="var(--accent)" />
      <rect x="9" y="17" width="10" height="13" rx="2" fill="var(--panel)" opacity="0.9" />
      <rect x="23" y="18" width="16" height="3" rx="1.5" fill="var(--panel)" opacity="0.9" />
      <rect x="23" y="24" width="12" height="3" rx="1.5" fill="var(--panel)" opacity="0.6" />
      <rect x="23" y="30" width="14" height="3" rx="1.5" fill="var(--panel)" opacity="0.6" />
    </svg>
  );
}

function Notes({ note, lang }: { note: ReleaseNote; lang: Lang }) {
  return (
    <>
      <h3>
        v{note.version} <span className="muted small">{formatNoteDate(note.date, lang)}</span>
      </h3>
      <ul>
        {note[lang].map((line) => (
          <li key={line}>{line}</li>
        ))}
      </ul>
    </>
  );
}

/** Downloadkaart met taalwissel NL/FR. De taal komt uit ?lang= of de browsertaal. */
export function DownloadCard({ version, url, fileName, size, sha256, notes }: DownloadCardProps) {
  const [lang, setLang] = useState<Lang>("nl");

  useEffect(() => {
    setLang(pickLang(new URLSearchParams(window.location.search).get("lang"), navigator.language));
  }, []);

  useEffect(() => {
    document.documentElement.lang = lang;
  }, [lang]);

  function choose(next: Lang) {
    setLang(next);
    const params = new URLSearchParams(window.location.search);
    params.set("lang", next);
    window.history.replaceState(null, "", `?${params}`);
  }

  const t = DOWNLOAD_TEXT[lang];
  const current = notes.find((n) => n.version === version);
  const older = notes.filter((n) => n.version !== version);

  return (
    <div className="dl-page">
      <header className="dl-top">
        <a className="dl-brand" href="/">ProjectX</a>
        <div className="dl-lang" role="group" aria-label="Taal / Langue">
          {LANGS.map((l) => (
            <button key={l} type="button" aria-pressed={l === lang} onClick={() => choose(l)}>
              {l.toUpperCase()}
            </button>
          ))}
        </div>
      </header>

      <section className="panel dl-card">
        <Logo />
        <h1>ProjectX eID</h1>
        <p className="muted">{t.tagline}</p>
        <p className="dl-version">
          <span className="dl-dot" aria-hidden="true" />
          <code>v{version}</code> <span className="muted small">{t.available}</span>
        </p>
        <a className="button dl-button" href={url} download={fileName}>
          {t.download(version)}
        </a>
        <p className="muted small">{t.requirements}</p>
        {(size || sha256) && (
          <dl className="dl-meta small">
            {size && (
              <div>
                <dt>{t.size}</dt>
                <dd>{size}</dd>
              </div>
            )}
            {sha256 && (
              <div>
                <dt>{t.checksum}</dt>
                <dd>
                  <code>{sha256}</code>
                </dd>
              </div>
            )}
          </dl>
        )}
      </section>

      <section className="panel dl-notes" aria-labelledby="dl-notes-title">
        <h2 id="dl-notes-title">{t.notesTitle}</h2>
        {current ? <Notes note={current} lang={lang} /> : <p className="muted">{t.noNotes}</p>}
        {older.length > 0 && (
          <details>
            <summary>{t.older}</summary>
            {older.map((note) => (
              <Notes key={note.version} note={note} lang={lang} />
            ))}
          </details>
        )}
        <p className="muted small">
          {t.silent} <code>{fileName} /VERYSILENT /SUPPRESSMSGBOXES</code>
        </p>
      </section>
    </div>
  );
}
