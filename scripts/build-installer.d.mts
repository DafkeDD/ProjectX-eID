export interface InstallerConfig {
  origins: string[];
  authOrigins: string[];
  testpage: boolean;
  setupName: string;
}
export interface InstallerStep {
  command: string;
  args: string[];
  cwd: string;
}
export function readInstallerConfig(raw: unknown): InstallerConfig;
export function installerSteps(
  config: InstallerConfig,
  paths: { eidRepo: string; outDir: string; workDir: string; iscc?: string; node?: string },
): { version: string; exe: string; setup: string; steps: InstallerStep[] };
