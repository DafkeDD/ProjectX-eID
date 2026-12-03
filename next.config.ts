import type { NextConfig } from "next";

const nextConfig: NextConfig = {
  reactStrictMode: true,
  // Zelfstandige server in .next/standalone, voor het Docker-image (zie Dockerfile en deploy/).
  output: "standalone",
};

export default nextConfig;
