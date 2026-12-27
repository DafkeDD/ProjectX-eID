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
    version: "0.1.4",
    date: "2026-12-27",
    nl: [
      "Het eID-programma is herschreven: veel kleiner (de setup gaat van 23 naar 2 MB) en het gebruikt minder geheugen. Een bestaande installatie wordt bijgewerkt en behoudt haar instellingen.",
      "Nieuw icoontje naast de klok: je ziet of het programma draait en of je kaart in de lezer zit, en je opent er de testpagina's.",
      "Nieuwe testpagina voor toestellen die metingen sturen via een COM-poort of als bestand in een map.",
      "Metingen van een toestel op een COM-poort gaan naar de websites die je daarvoor toelaat. Van een Nidek Tonoref II of III worden de waarden per oog gelezen.",
      "Metingen kunnen ook uit bestanden in een map komen, zoals de XML van een Tonoref. Je kiest de map door te bladeren, en bekijkt of haalt oudere bestanden op.",
      "Nieuwe printerpagina: kies per soort document een vaste printer, lade en papier. Websites die je toelaat, drukken dan af zonder afdrukvenster, ook etiketten met een barcode of QR-code en tickets.",
    ],
    fr: [
      "Le programme eID a été réécrit : il est beaucoup plus petit (l'installation passe de 23 à 2 Mo) et utilise moins de mémoire. Une installation existante est mise à jour et garde ses réglages.",
      "Nouvelle icône à côté de l'horloge : elle indique si le programme tourne et si votre carte est dans le lecteur, et ouvre les pages de test.",
      "Nouvelle page de test pour les appareils qui envoient des mesures par un port COM ou sous forme de fichier dans un dossier.",
      "Les mesures d'un appareil sur un port COM sont transmises aux sites que vous autorisez. Pour un Nidek Tonoref II ou III, les valeurs sont lues par œil.",
      "Les mesures peuvent aussi venir de fichiers dans un dossier, comme le XML d'un Tonoref. Vous choisissez le dossier en parcourant le PC, et pouvez consulter ou récupérer d'anciens fichiers.",
      "Nouvelle page Imprimantes : choisissez une imprimante, un bac et un papier fixes par type de document. Les sites que vous autorisez impriment alors sans fenêtre d'impression, y compris des étiquettes avec code-barres ou code QR et des tickets.",
    ],
  },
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
