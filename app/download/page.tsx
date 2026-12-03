import type { Metadata } from "next";
import { DownloadCard } from "@/components/download-card";
import { formatSize, setupInfo } from "@/lib/download";
import { RELEASE_NOTES } from "@/lib/releasenotes";
import pkg from "@/package.json";

export const metadata: Metadata = {
  title: "ProjectX eID downloaden",
  description: "Download het eID-programma voor Windows · Téléchargez le programme eID pour Windows",
};

// Bij het bouwen vastgelegd: versie, grootte en controlesom van de setup die in het image zit.
export const dynamic = "force-static";

export default function DownloadPage() {
  const setup = setupInfo(pkg.version);
  return (
    <main>
      <DownloadCard
        version={pkg.version}
        url={setup.url}
        fileName={setup.fileName}
        {...(setup.size ? { size: formatSize(setup.size) } : {})}
        {...(setup.sha256 ? { sha256: setup.sha256 } : {})}
        notes={RELEASE_NOTES}
      />
    </main>
  );
}
