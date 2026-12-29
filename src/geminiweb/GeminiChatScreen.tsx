// Central's own Gemini chat (T-210): draws a GeminiChat. Built from the approved mockup
// brain/design/mockups/gemini-chat-native.html.
import type { GeminiChat } from "./chat";

export interface GeminiChatScreenProps {
  gemini: GeminiChat;
  /** Swaps this screen for Google's own page. */
  onShowPage: () => void;
  /** Opens Google's sign-in on its own page. */
  onSignIn: () => void;
  onOpenInBrowser: () => void;
  /** Starts a new Central chat with a reply; `question` is the message it answered. */
  onContinue: (question: string | null, reply: string) => void;
}

export default function GeminiChatScreen(props: GeminiChatScreenProps) {
  return <section aria-label="Gemini">{props.gemini.status}</section>;
}
