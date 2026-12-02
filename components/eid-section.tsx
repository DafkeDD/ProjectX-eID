"use client";

import dynamic from "next/dynamic";

// De lezer praat met 127.0.0.1 en leest ?mock=1 uit de adresbalk: alleen in de browser renderen.
const EidSection = dynamic(
  async () => {
    const [{ ProjectEidProvider }, { EidReaderPanel }] = await Promise.all([import("./eid-provider"), import("./eid-reader")]);
    return function EidSectionInner() {
      return (
        <ProjectEidProvider>
          <EidReaderPanel />
        </ProjectEidProvider>
      );
    };
  },
  { ssr: false, loading: () => <p className="muted">eID-lezer laden…</p> },
);

export default EidSection;
