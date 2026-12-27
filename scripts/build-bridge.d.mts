import type { InstallerConfig } from "./build-installer.mjs";
export function embeddedSettings(config: InstallerConfig): { origins: string[]; authOrigins?: string[]; testpage?: false };
export function exeFileName(platform?: string, arch?: string): string;
export function buildBridge(options?: { outDir?: string }): Promise<{ exe: string; version: string; sha256: string }>;
