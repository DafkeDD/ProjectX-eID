/**
 * Releasenotes per versie, in het Nederlands en het Frans, voor de downloadpagina (/download).
 * Nieuwste versie bovenaan. Een test controleert dat de versie uit package.json hier in beide talen staat:
 * na `npm run version:patch` dus eerst de notes aanvullen.
 */
export interface ReleaseNote {
  version: string;
  /** Datum van de release, JJJJ-MM-DD. */
  date: string;
  nl: string[];
  fr: string[];
}

export const RELEASE_NOTES: ReleaseNote[] = [
  {
    version: "0.1.3",
    date: "2026-12-26",
    nl: ["De testomgevingen van ProjectX-Pasport (pasport-qa.dafkedd.be en pasport-acc.dafkedd.be) mogen je eID lezen en je laten aanmelden met PIN."],
    fr: ["Les environnements de test de ProjectX-Pasport (pasport-qa.dafkedd.be et pasport-acc.dafkedd.be) peuvent lire votre eID et vous connecter avec votre code PIN."],
  },
  {
    version: "0.1.2",
    date: "2026-12-03",
    nl: ["Nieuwe downloadpagina met de laatste versie van het eID-programma en de releasenotes in het Nederlands en het Frans."],
    fr: ["Nouvelle page de téléchargement avec la dernière version du programme eID et les notes de version en néerlandais et en français."],
  },
  {
    version: "0.1.1",
    date: "2026-12-03",
    nl: [
      "ProjectX draait nu op een eigen server, met aparte omgevingen voor test (QA), acceptatie (ACC) en productie.",
      "Het eID-programma wordt gebouwd uit het pakket @dafkedd/eid, dat nu samen met ProjectX wordt beheerd en gepubliceerd.",
    ],
    fr: [
      "ProjectX tourne désormais sur son propre serveur, avec des environnements séparés pour le test (QA), l'acceptation (ACC) et la production.",
      "Le programme eID est construit à partir du paquet @dafkedd/eid, désormais géré et publié avec ProjectX.",
    ],
  },
  {
    version: "0.1.0",
    date: "2026-12-02",
    nl: [
      "Eerste versie: je Belgische eID inlezen in de browser, met afgeschermde persoonsgegevens.",
      "Windows-setup voor het eID-programma: installeren zonder beheerdersrechten, start daarna vanzelf.",
    ],
    fr: [
      "Première version : lire votre carte eID belge dans le navigateur, avec les données personnelles masquées.",
      "Installation Windows du programme eID : sans droits d'administrateur, il démarre ensuite automatiquement.",
    ],
  },
];

/** De notes van één versie, of undefined. */
export function releaseNote(version: string): ReleaseNote | undefined {
  return RELEASE_NOTES.find((note) => note.version === version);
}
