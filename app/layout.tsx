import type { Metadata } from "next";
import "./globals.css";

export const metadata: Metadata = {
  title: "ProjectX eID",
  description: "Belgische eID inlezen",
};

export default function RootLayout({ children }: { children: React.ReactNode }) {
  return (
    <html lang="nl">
      <body>{children}</body>
    </html>
  );
}
