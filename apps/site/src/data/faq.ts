export type Question = { id?: string; question: string; answer: string; more?: { path: string; label: string } };

export const FAQ: Question[] = [
  {
    question: "Is Gaz free?",
    answer: "Yes. Gaz is open source under GPL-3.0. You don’t need a Gaz account or subscription to browse.",
  },
  {
    question: "What can I bring over from Arc?",
    answer: "Choose the spaces you want to import. Gaz keeps their pinned tabs, nested folders, favorites, split views, themes and link rules. On Mac, you can also import saved passwords and cookies.",
    more: { path: "arc/", label: "See how to switch from Arc." },
  },
  {
    question: "Does Gaz include AI?",
    answer: "The desktop browser has no built-in AI. If you want to automate a task, install the Command Line plugin and connect your own tools. The mobile apps offer optional on-device features.",
    more: { path: "cli/", label: "Explore the ardia CLI." },
  },
  {
    question: "Which platforms does Gaz run on?",
    answer:
      "Gaz runs on macOS (Apple Silicon and Intel, macOS 14 Sonoma+), Windows 10 and 11 (x64 and Arm64), Linux (x86-64 and Arm64, on Wayland and X11), iPhone and iPad (TestFlight), and Android (signed APK).",
    more: { path: "downloads/", label: "Download for your platform." },
  },
  {
    question: "How does Gaz compare with Dia and Helium?",
    answer: "Gaz shares Helium’s Chromium privacy patches and includes uBlock Origin. You can put tabs at the top or in a sidebar, group them in folders and open up to three pages together. Our Mac benchmarks compare all three browsers.",
    more: { path: "vs/dia/", label: "Compare Gaz and Dia." },
  },
  {
    id: "install",
    question: "Which build should I install?",
    answer: "For everyday use on Apple silicon, choose the stable Mac download. Open the disk image and drag Gaz into Applications. Nightly builds let you try changes before the next stable release and may have bugs.",
  },
  {
    question: "Do I need an account to sync?",
    answer: "No. Gaz encrypts your data end to end and syncs it through iCloud Drive or a folder you choose. You control where the synced files live.",
  },
  {
    question: "What does it collect?",
    answer:
      "Nothing. Gaz has no telemetry: no usage stats, no crash reports and no ID. It still makes some requests of its own, such as search suggestions and security data from Google. The optional ardia command is a separate program with its own usage reporting, which you can turn off.",
    more: { path: "privacy/", label: "Read what Gaz connects to." },
  },
  {
    question: "What does this website collect?",
    answer: "This website has no analytics. It doesn’t count your visits or clicks, and it doesn’t record your screen.",
  },
  { question: "Where does the name come from?", answer: "Gaz combines Arc and Dia, the two browsers that inspired the original sidebar and window design." },
];

export const faqJsonLd = () => ({
  "@context": "https://schema.org",
  "@type": "FAQPage",
  mainEntity: FAQ.map((q) => ({ "@type": "Question", name: q.question, acceptedAnswer: { "@type": "Answer", text: q.answer } })),
});
