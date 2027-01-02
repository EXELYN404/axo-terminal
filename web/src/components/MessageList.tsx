import {
  AssistantRuntimeProvider,
  MessagePrimitive,
  ThreadPrimitive,
  useAuiState,
  useExternalStoreRuntime,
  type AppendMessage,
  type TextMessagePartProps,
  type ThreadMessageLike,
} from "@assistant-ui/react";
import { Download, TriangleAlert } from "lucide-react";
import { useCallback, useRef } from "react";
import type { ChatMessage } from "../../shared/types";
import { ApprovalCard } from "./ApprovalCard";
import { ArtifactScreenshotCard } from "./ArtifactScreenshotCard";
import { CouncilCard } from "./CouncilCard";
import { AssistantMarkdown } from "./Markdown";
import { AxoToolPart } from "./ToolLog";

type AxoPart = Exclude<ThreadMessageLike["content"], string>[number];

const ASSISTANT_COMPONENTS = {
  Text: AssistantMarkdown,
  tools: { Override: AxoToolPart },
};

function AxoUserText({ text }: TextMessagePartProps) {
  return <span className="axo-user-text">{text}</span>;
}

const USER_COMPONENTS = { Text: AxoUserText };

/**
 * Convert one stored Axo message into the assistant-ui message model.
 * Tool events become real tool-call parts so assistant-ui renders them as
 * tool UI. The full Axo message travels in metadata.custom for approval,
 * artifact and error surfaces.
 */
function convertAxoMessage(message: ChatMessage): ThreadMessageLike {
  const metadata = { custom: { axo: message } };
  const createdAt = new Date(message.createdAt);

  if (message.role === "user") {
    return {
      id: message.id,
      role: "user",
      createdAt,
      metadata,
      content: [{ type: "text", text: message.content }],
    };
  }

  const content: AxoPart[] = [];
  for (const tool of message.tools ?? []) {
    const args = {
      detail: tool.detail ?? "",
      ms: tool.ms ?? null,
      state: tool.status,
      args: tool.args ?? null,
      result: tool.result ?? null,
    };
    content.push({
      type: "tool-call",
      toolCallId: tool.id,
      toolName: tool.name,
      args,
      argsText: JSON.stringify(args),
      result: tool.detail ?? null,
      isError: tool.status === "failed",
    });
  }
  if (message.content) {
    content.push({ type: "text", text: message.content });
  }

  const status: ThreadMessageLike["status"] = message.streaming
    ? { type: "running" }
    : message.error
      ? { type: "incomplete", reason: "error" }
      : { type: "complete", reason: "stop" };

  return {
    id: message.id,
    role: "assistant",
    createdAt,
    metadata,
    content,
    status,
  };
}

function AxoUserMessage() {
  return (
    <MessagePrimitive.Root className="axo-msg axo-msg-user">
      <div className="axo-bubble axo-bubble-user">
        <MessagePrimitive.Parts components={USER_COMPONENTS} />
      </div>
    </MessagePrimitive.Root>
  );
}

function AxoAssistantMessage({ onDecide }: { onDecide: (id: string, approve: boolean) => void }) {
  const axo = useAuiState(
    (state) => state.message.metadata.custom?.axo as ChatMessage | undefined,
  );
  const hasBody = Boolean(axo?.content || axo?.tools?.length);

  return (
    <article className="axo-msg axo-msg-assistant">
      {hasBody ? (
        <MessagePrimitive.Root className="axo-assistant-bubble">
          <MessagePrimitive.Parts components={ASSISTANT_COMPONENTS} />
        </MessagePrimitive.Root>
      ) : null}
      {axo?.streaming && !axo.content ? (
        <div className="chat-typing" role="status" aria-label="AXO AGENT is thinking">
          <i />
          <i />
          <i />
        </div>
      ) : null}
      {axo?.council?.length ? <CouncilCard views={axo.council} /> : null}
      {axo?.approval ? <ApprovalCard approval={axo.approval} onDecide={onDecide} /> : null}
      {axo?.artifacts?.length
        ? axo.artifacts.map((artifact) => (
            <ArtifactScreenshotCard key={`${artifact.path}-${artifact.title}`} artifact={artifact} />
          ))
        : null}
      {axo?.error ? (
        <p className="axo-msg-error">
          <TriangleAlert size={14} strokeWidth={1.9} />
          {axo.error}
        </p>
      ) : null}
      {axo?.content ? (
        <div className="axo-msg-foot">
          <button
            type="button"
            className="axo-msg-chip"
            aria-label="Export reply as Markdown"
            onClick={() => {
              const blob = new Blob([axo.content], { type: "text/markdown" });
              const url = URL.createObjectURL(blob);
              const a = document.createElement("a");
              a.href = url;
              a.download = `axo-reply-${Date.now()}.md`;
              a.click();
              URL.revokeObjectURL(url);
            }}
          >
            <Download size={12} strokeWidth={1.9} />
            <span>Export</span>
          </button>
        </div>
      ) : null}
    </article>
  );
}

export function MessageList({
  messages,
  streaming,
  onSend,
  onStop,
  onDecide,
}: {
  messages: ChatMessage[];
  streaming: boolean;
  onSend: (text: string) => void | Promise<void>;
  onStop: () => void;
  onDecide: (id: string, approve: boolean) => void;
}) {
  const sendRef = useRef(onSend);
  sendRef.current = onSend;
  const stopRef = useRef(onStop);
  stopRef.current = onStop;

  const onNew = useCallback(async (message: AppendMessage) => {
    const text = message.content
      .map((part) => (part.type === "text" ? part.text : ""))
      .join("\n")
      .trim();
    if (text) await sendRef.current(text);
  }, []);

  const runtime = useExternalStoreRuntime<ChatMessage>({
    messages,
    convertMessage: convertAxoMessage,
    isRunning: streaming,
    onNew,
    onCancel: async () => {
      stopRef.current();
    },
  });

  return (
    <AssistantRuntimeProvider runtime={runtime}>
      <ThreadPrimitive.Root className="axo-thread">
        <ThreadPrimitive.Messages>
          {({ message }) =>
            message.role === "user" ? (
              <AxoUserMessage />
            ) : (
              <AxoAssistantMessage onDecide={onDecide} />
            )
          }
        </ThreadPrimitive.Messages>
      </ThreadPrimitive.Root>
    </AssistantRuntimeProvider>
  );
}
