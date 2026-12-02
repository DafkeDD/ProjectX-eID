import { EidClient, type EidClientLike } from "@dafkedd/eid/react";
import { MockEidClient } from "@dafkedd/eid/mock";

/**
 * Kiest de client voor <EidProvider>.
 * - Standaard: de echte bridge (`dafke-eid`) op 127.0.0.1.
 * - `?mock=1` in de adresbalk: virtuele kaart, handig zonder kaartlezer.
 */
export function createEidClient(search: string | URLSearchParams = ""): EidClientLike {
  const params = typeof search === "string" ? new URLSearchParams(search) : search;
  if (params.get("mock") === "1") return new MockEidClient();
  const url = process.env.NEXT_PUBLIC_EID_BRIDGE_URL;
  return new EidClient(url ? { url } : {});
}
