"use client";

import { useState, type ReactNode } from "react";
import { EidProvider } from "@dafkedd/eid/react";
import { createEidClient } from "@/lib/eid-client";

/** Zet de eID-client klaar voor alles eronder (useEid, useEidLogin). */
export function ProjectEidProvider({ children }: { children: ReactNode }) {
  const [client] = useState(() => createEidClient(typeof window === "undefined" ? "" : window.location.search));
  return <EidProvider client={client}>{children}</EidProvider>;
}
