/*
 * Nep-PC/SC-bibliotheek (pcsc-lite-ABI, Linux) met één lezer en een leesbare voorbeeld-eID. Zowel het
 * Node- als het Rust-programma laadt ze als libpcsclite.so.1 (LD_LIBRARY_PATH), zodat hun echte
 * PC/SC-koppeling getest en vergeleken kan worden zonder kaartlezer.
 *
 * De omgevingsvariabele FAKE_EID_DIR wijst naar een map met:
 *   df014031, …     inhoud van de kaartbestanden (naam = pad in hex)
 *   kaartgegevens   antwoord op GET CARD DATA
 *   handtekening    antwoord op PSO: COMPUTE DIGITAL SIGNATURE
 *   kaart           bestaat dit bestand, dan zit de kaart in de lezer
 *   apdu.log        hierin komt elk commando dat de kaart krijgt (hex)
 * De PIN is 1234; na drie foute pogingen is hij geblokkeerd.
 */
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

typedef unsigned long DWORD;
typedef long LONG;

typedef struct {
  const char *szReader;
  void *pvUserData;
  DWORD dwCurrentState;
  DWORD dwEventState;
  DWORD cbAtr;
  unsigned char rgbAtr[33];
} SCARD_READERSTATE;

typedef struct {
  DWORD dwProtocol;
  DWORD cbPciLength;
} SCARD_IO_REQUEST;

const SCARD_IO_REQUEST g_rgSCardT0Pci = {1, sizeof(SCARD_IO_REQUEST)};
const SCARD_IO_REQUEST g_rgSCardT1Pci = {2, sizeof(SCARD_IO_REQUEST)};
const SCARD_IO_REQUEST g_rgSCardRawPci = {4, sizeof(SCARD_IO_REQUEST)};

#define OK 0
#define ERR(code) ((LONG)(code))
#define E_CANCELLED ERR(0x80100002)
#define E_INVALID_HANDLE ERR(0x80100003)
#define E_INVALID_PARAMETER ERR(0x80100004)
#define E_INSUFFICIENT_BUFFER ERR(0x80100008)
#define E_UNKNOWN_READER ERR(0x80100009)
#define E_TIMEOUT ERR(0x8010000A)
#define E_NO_SMARTCARD ERR(0x8010000C)
#define W_REMOVED_CARD ERR(0x80100069)

#define HANDLE 77
#define EMPTY 0x0010
#define PRESENT 0x0020
#define CHANGED 0x0002

static const char READER[] = "Nep eID-lezer 00 00";
static const unsigned char ATR[] = {0x3b, 0x7f, 0x96, 0x00, 0x00, 0x80, 0x31, 0x80, 0x65, 0xb0,
                                    0x85, 0x04, 0x01, 0x20, 0x12, 0x0f, 0xff, 0x82, 0x90, 0x00};
static volatile int cancelled = 0;
static int tries = 3, verified = 0;
static unsigned char file[32768];
static size_t file_len = 0;

static FILE *open_in_dir(const char *name, const char *mode) {
  char path[1024];
  const char *dir = getenv("FAKE_EID_DIR");
  snprintf(path, sizeof path, "%s/%s", dir ? dir : ".", name);
  return fopen(path, mode);
}

static int load(const char *name, unsigned char *out, size_t max, size_t *len) {
  FILE *f = open_in_dir(name, "rb");
  if (!f) return 0;
  *len = fread(out, 1, max, f);
  fclose(f);
  return 1;
}

static int card_present(void) {
  FILE *f = open_in_dir("kaart", "rb");
  if (!f) return 0;
  fclose(f);
  return 1;
}

LONG SCardEstablishContext(DWORD scope, const void *r1, const void *r2, long *ctx) {
  (void)scope; (void)r1; (void)r2;
  static long next = 1000;
  *ctx = next++;
  return OK;
}
LONG SCardReleaseContext(long ctx) { (void)ctx; return OK; }
LONG SCardIsValidContext(long ctx) { (void)ctx; return OK; }
LONG SCardCancel(long ctx) { (void)ctx; cancelled = 1; return OK; }

LONG SCardListReaders(long ctx, const char *groups, char *readers, DWORD *len) {
  (void)ctx; (void)groups;
  DWORD needed = sizeof(READER) + 1; /* naam, \0 en de afsluitende \0 */
  DWORD given = *len;
  *len = needed;
  if (readers == NULL) return OK;
  if (given < needed) return E_INSUFFICIENT_BUFFER;
  memcpy(readers, READER, sizeof(READER));
  readers[needed - 1] = 0;
  return OK;
}

LONG SCardGetStatusChange(long ctx, DWORD timeout, SCARD_READERSTATE *states, DWORD n) {
  (void)ctx;
  for (DWORD waited = 0;; waited += 10) {
    int changed = 0;
    for (DWORD i = 0; i < n; i++) {
      if (strcmp(states[i].szReader, READER) != 0) return E_UNKNOWN_READER;
      DWORD now = card_present() ? PRESENT : EMPTY;
      states[i].cbAtr = 0;
      if (now == PRESENT) {
        states[i].cbAtr = sizeof(ATR);
        memcpy(states[i].rgbAtr, ATR, sizeof(ATR));
      }
      if ((states[i].dwCurrentState & (PRESENT | EMPTY)) != now) {
        now |= CHANGED;
        changed = 1;
      }
      states[i].dwEventState = now;
    }
    if (changed) return OK;
    if (cancelled) { cancelled = 0; return E_CANCELLED; }
    if (waited >= timeout) return E_TIMEOUT;
    usleep(10000);
  }
}

LONG SCardConnect(long ctx, const char *reader, DWORD share, DWORD protocols, long *handle, DWORD *active) {
  (void)ctx;
  if (share != 2 || protocols != 3) return E_INVALID_PARAMETER;
  if (strcmp(reader, READER) != 0) return E_UNKNOWN_READER;
  if (!card_present()) return E_NO_SMARTCARD;
  *handle = HANDLE;
  *active = 2; /* T=1 */
  return OK;
}

LONG SCardReconnect(long h, DWORD share, DWORD protocols, DWORD init, DWORD *active) {
  (void)share; (void)protocols; (void)init;
  *active = 2;
  return h == HANDLE ? OK : E_INVALID_HANDLE;
}

LONG SCardStatus(long h, char *names, DWORD *names_len, DWORD *state, DWORD *protocol, unsigned char *atr, DWORD *atr_len) {
  if (h != HANDLE) return E_INVALID_HANDLE;
  if (!card_present()) return W_REMOVED_CARD;
  DWORD names_max = names_len ? *names_len : 0, atr_max = atr_len ? *atr_len : 0;
  if (names_len) *names_len = sizeof(READER) + 1;
  if (atr_len) *atr_len = sizeof(ATR);
  if (state) *state = 0x0034;
  if (protocol) *protocol = 2;
  if ((names && names_max < sizeof(READER) + 1) || (atr && atr_max < sizeof(ATR))) return E_INSUFFICIENT_BUFFER;
  if (names) { memcpy(names, READER, sizeof(READER)); names[sizeof(READER)] = 0; }
  if (atr) memcpy(atr, ATR, sizeof(ATR));
  return OK;
}

/* Verwerkt een commando; geeft het statuswoord en zet de gegevens in `out`. */
static unsigned handle_apdu(const unsigned char *c, DWORD n, unsigned char *out, size_t *out_len) {
  static const unsigned char PIN[] = {0x24, 0x12, 0x34, 0xff, 0xff, 0xff, 0xff, 0xff};
  *out_len = 0;
  if (n < 4) return 0x6700;
  switch (c[1]) {
    case 0xa4: { /* SELECT */
      char name[9];
      if (n < 9) return 0x6700;
      snprintf(name, sizeof name, "%02x%02x%02x%02x", c[5], c[6], c[7], c[8]);
      return load(name, file, sizeof file, &file_len) ? 0x9000 : 0x6a82;
    }
    case 0xb0: { /* READ BINARY */
      size_t offset = (size_t)c[2] << 8 | c[3], want = c[4];
      if (offset >= file_len) return 0x6b00;
      *out_len = file_len - offset < want ? file_len - offset : want;
      memcpy(out, file + offset, *out_len);
      return 0x9000;
    }
    case 0xe4: return load("kaartgegevens", out, 256, out_len) ? 0x9000 : 0x6d00;
    case 0x20: /* VERIFY; zonder gegevens = status opvragen */
      if (tries == 0) return 0x6983;
      if (n <= 5) return verified ? 0x9000 : 0x63c0 | tries;
      if (n != 13 || memcmp(c + 5, PIN, 8) != 0) { verified = 0; return --tries ? 0x63c0 | tries : 0x6983; }
      tries = 3;
      verified = 1;
      return 0x9000;
    case 0x22: return 0x9000; /* MSE: SET */
    case 0x2a: /* PSO: CDS */
      if (!verified) return 0x6982;
      verified = 0;
      return load("handtekening", out, 256, out_len) ? 0x9000 : 0x6a88;
    default: return 0x6d00;
  }
}

LONG SCardTransmit(long h, const SCARD_IO_REQUEST *send_pci, const unsigned char *send, DWORD send_len,
                   SCARD_IO_REQUEST *recv_pci, unsigned char *recv, DWORD *recv_len) {
  (void)recv_pci;
  if (h != HANDLE) return E_INVALID_HANDLE;
  if (send_pci == NULL || send_pci->dwProtocol != 2 || send_pci->cbPciLength != sizeof(SCARD_IO_REQUEST)) return E_INVALID_PARAMETER;
  if (!card_present()) return W_REMOVED_CARD;
  FILE *log = open_in_dir("apdu.log", "a");
  if (log) {
    for (DWORD i = 0; i < send_len; i++) fprintf(log, "%02x", send[i]);
    fputc('\n', log);
    fclose(log);
  }
  unsigned char out[256];
  size_t len;
  unsigned sw = handle_apdu(send, send_len, out, &len);
  if (*recv_len < len + 2) return E_INSUFFICIENT_BUFFER;
  memcpy(recv, out, len);
  recv[len] = (unsigned char)(sw >> 8);
  recv[len + 1] = (unsigned char)sw;
  *recv_len = len + 2;
  return OK;
}

LONG SCardBeginTransaction(long h) { return h == HANDLE ? OK : E_INVALID_HANDLE; }
LONG SCardEndTransaction(long h, DWORD disposition) { (void)disposition; return h == HANDLE ? OK : E_INVALID_HANDLE; }
LONG SCardDisconnect(long h, DWORD disposition) {
  /* 0 = kaart laten zitten zoals ze is; iets anders zou ze resetten. */
  return h != HANDLE ? E_INVALID_HANDLE : disposition == 0 ? OK : E_INVALID_PARAMETER;
}
LONG SCardGetAttrib(long h, DWORD id, unsigned char *value, DWORD *len) { (void)h; (void)id; (void)value; (void)len; return E_INVALID_PARAMETER; }
LONG SCardSetAttrib(long h, DWORD id, const unsigned char *value, DWORD len) { (void)h; (void)id; (void)value; (void)len; return E_INVALID_PARAMETER; }
LONG SCardControl(long h, DWORD code, const void *in, DWORD in_len, void *out, DWORD out_len, DWORD *returned) {
  (void)h; (void)code; (void)in; (void)in_len; (void)out; (void)out_len; (void)returned;
  return E_INVALID_PARAMETER;
}
LONG SCardListReaderGroups(long ctx, char *groups, DWORD *len) { (void)ctx; (void)groups; *len = 0; return OK; }
const char *pcsc_stringify_error(LONG code) { (void)code; return "fout"; }
