export function bridgeFileName(platform?: string, arch?: string): string;
export function buildBridge(options?: { outDir?: string }): Promise<{ exe: string; version: string; sha256: string }>;
