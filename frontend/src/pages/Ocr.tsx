import { useEffect, useRef, useState } from "react";
import { flushSync } from "react-dom";
import { listen } from "@tauri-apps/api/event";
import { api, type OcrRectangle, type OcrResult, type OcrSnapshot } from "../api";

type Gesture = { mode: "draw" | "move" | "resize"; x: number; y: number; initial: OcrRectangle };
const empty: OcrResult = { original: "", translation: "", lines: [], translations: [], status: "", show_original: true };

type Layout = "auto" | "inline" | "panel";

function hasInlineSpace(rect: OcrRectangle, result: OcrResult, viewportHeight: number) {
  if (result.lines.length < 2 || result.lines.length !== result.translations.length) return false;
  return result.lines.every((line, index) => {
    const width = Math.max(100, Math.min(rect.width - line.x, 480));
    const estimatedRows = Math.max(1, Math.ceil(result.translations[index].length * 14 / width));
    const needed = estimatedRows * 19 + 8;
    const nextTop = result.lines[index + 1]?.y ?? viewportHeight - rect.y;
    return nextTop - (line.y + line.height) >= needed;
  });
}

// A virtual desktop may contain gaps. Place controls on the display containing
// the largest part of the selection, using the same scale as the snapshot.
function displayFor(snapshot: OcrSnapshot | null, rect: OcrRectangle | null) {
  let best = { x: 0, y: 0, width: window.innerWidth, height: window.innerHeight };
  if (!snapshot) return best;
  const { desktop, displays } = snapshot;
  const sx = best.width / desktop.width, sy = best.height / desktop.height;
  let largest = -1;
  for (const display of displays) {
    const x = (display.x - desktop.x) * sx, y = (display.y - desktop.y) * sy;
    const width = display.width * sx, height = display.height * sy;
    const area = rect ? Math.max(0, Math.min(rect.x + rect.width, x + width) - Math.max(rect.x, x))
      * Math.max(0, Math.min(rect.y + rect.height, y + height) - Math.max(rect.y, y)) : 0;
    if (area > largest) { best = { x, y, width, height }; largest = area; }
  }
  return best;
}

function panelPosition(rect: OcrRectangle, viewportWidth: number, viewportHeight: number, offset: { x: number; y: number }) {
  const width = Math.min(400, Math.max(260, viewportWidth - 24));
  const height = Math.min(300, viewportHeight - 24);
  const preferredX = rect.x + rect.width + 14 + width <= viewportWidth ? rect.x + rect.width + 14
    : rect.x - width - 14 >= 0 ? rect.x - width - 14 : rect.x;
  const preferredY = Math.min(rect.y, viewportHeight - height - 12);
  return { left: Math.max(12, Math.min(viewportWidth - width - 12, preferredX + offset.x)),
    top: Math.max(12, Math.min(viewportHeight - height - 12, preferredY + offset.y)), width, maxHeight: height };
}

function actionPosition(rect: OcrRectangle, viewportWidth: number, viewportHeight: number) {
  const width = 68, height = 28, margin = 10, edge = 6;
  const right = rect.x + rect.width + margin;
  const x = right + width <= viewportWidth - edge
    ? right
    : Math.min(Math.max(0, viewportWidth - width - edge), Math.max(edge, rect.x + rect.width - width));
  const y = Math.max(edge, Math.min(viewportHeight - height - edge, rect.y + rect.height - height));
  return { left: x - rect.x, top: y - rect.y };
}

export function OcrPage() {
  const [snapshot, setSnapshot] = useState<OcrSnapshot | null>(null);
  const [selection, setSelection] = useState<OcrRectangle | null>(null);
  const selectionRef = useRef<OcrRectangle | null>(null);
  const [result, setResult] = useState<OcrResult>(empty);
  const [layout, setLayout] = useState<Layout>("auto");
  const [activeLine, setActiveLine] = useState(0);
  const [panelOffset, setPanelOffset] = useState({ x: 0, y: 0 });
  const panelDrag = useRef<{ x: number; y: number; offset: { x: number; y: number } } | null>(null);
  const gesture = useRef<Gesture | null>(null);
  const requestId = useRef(0);

  const close = async (confirm: boolean) => {
    const id = ++requestId.current;
    try {
      if (confirm) await api.confirmOcr();
      else await api.cancelOcr();
      if (id !== requestId.current) return;
      // The prewarmed WebView stays alive after hiding. Release the desktop image.
      setSnapshot(null);
      setSelection(null);
      setResult(empty);
      selectionRef.current = null;
      gesture.current = null;
      panelDrag.current = null;
    } catch (error) {
      if (id === requestId.current) setResult(current => ({ ...current, status: String(error) }));
    }
  };

  const prepare = async (requestedGeneration?: number) => {
    const id = ++requestId.current;
    try {
      const snapshot = await api.ocrSnapshot();
      if (id !== requestId.current) return;
      selectionRef.current = null;
      flushSync(() => {
        setSelection(null);
        setResult(empty);
        setLayout("auto");
        setPanelOffset({ x: 0, y: 0 });
        setSnapshot(snapshot);
      });
      // 页面仍隐藏；等真正用于绘制的图片解码完再显示窗口。
      const image = document.getElementById("ocr-screenshot") as HTMLImageElement | null;
      if (!image) throw new Error("OCR 截图图片未准备好");
      await image.decode();
      if (id !== requestId.current) return;
      await api.showOcr(snapshot.generation);
    } catch (error) {
      if (id !== requestId.current || requestedGeneration === undefined) return;
      setResult({ ...empty, status: String(error) });
      // 截图异常时仍显示可取消的窗口，避免快捷键看起来完全没有反应。
      await api.showOcr(requestedGeneration).catch(console.error);
    }
  };
  useEffect(() => {
    let active = true;
    const pending = listen<number>("ocr-reset", event => { void prepare(event.payload); });
    // 先订阅事件，再检查快照，避免首次窗口尚未加载时漏掉快捷键。
    void pending.then(() => { if (active) void prepare(); });
    const onKey = (event: KeyboardEvent) => { if (event.key === "Escape") void close(false); };
    window.addEventListener("keydown", onKey);
    return () => { active = false; window.removeEventListener("keydown", onKey); void pending.then(stop => stop()); };
  }, []);

  const recognize = async (rect: OcrRectangle) => {
    if (rect.width < 8 || rect.height < 8) return;
    const id = ++requestId.current;
    setResult({ ...empty, status: "正在识别…" });
    try {
      const recognized = await api.recognizeOcr(rect, window.innerWidth, window.innerHeight);
      if (id === requestId.current) { setResult(recognized); setActiveLine(0); }
    } catch (error) {
      if (id === requestId.current) setResult({ ...empty, status: String(error) });
    }
  };

  const begin = (event: React.PointerEvent, mode: Gesture["mode"], initial: OcrRectangle) => {
    event.stopPropagation();
    event.preventDefault();
    ++requestId.current;
    gesture.current = { mode, x: event.clientX, y: event.clientY, initial };
    event.currentTarget.setPointerCapture(event.pointerId);
    setResult(empty);
    setPanelOffset({ x: 0, y: 0 });
    if (mode === "draw") { selectionRef.current = initial; setSelection(initial); }
  };
  const move = (event: React.PointerEvent) => {
    const active = gesture.current;
    if (!active) return;
    const dx = event.clientX - active.x, dy = event.clientY - active.y;
    const r = active.initial;
    let next: OcrRectangle;
    if (active.mode === "draw") {
      next = { x: Math.min(r.x, event.clientX), y: Math.min(r.y, event.clientY), width: Math.abs(dx), height: Math.abs(dy) };
    } else if (active.mode === "move") {
      next = { ...r, x: Math.max(0, Math.min(window.innerWidth - r.width, r.x + dx)), y: Math.max(0, Math.min(window.innerHeight - r.height, r.y + dy)) };
    } else {
      next = { ...r, width: Math.max(8, Math.min(window.innerWidth - r.x, r.width + dx)), height: Math.max(8, Math.min(window.innerHeight - r.y, r.height + dy)) };
    }
    selectionRef.current = next;
    setSelection(next);
  };
  const end = () => {
    if (!gesture.current) return;
    gesture.current = null;
    if (selectionRef.current) void recognize(selectionRef.current);
  };

  const display = displayFor(snapshot, selection);
  const local = selection && { ...selection, x: selection.x - display.x, y: selection.y - display.y };
  const panel = local && panelPosition(local, display.width, display.height, panelOffset);
  const paired = result.lines.length >= 2 && result.lines.length === result.translations.length;
  const autoInline = !!local && paired && hasInlineSpace(local, result, display.height);
  const showPanel = !!result.translation && (layout === "panel" || (layout === "auto" && !autoInline && (paired || result.original.includes("\n"))));
  const showInline = !!result.translation && !showPanel && paired;

  return <main className="relative h-full w-full overflow-hidden"
    onPointerDown={event => begin(event, "draw", { x: event.clientX, y: event.clientY, width: 0, height: 0 })}
    onPointerMove={move} onPointerUp={end}>
    {snapshot && <img id="ocr-screenshot" src={snapshot.image} alt="屏幕截图" draggable={false} className="pointer-events-none absolute inset-0 h-full w-full object-fill" />}
    {selection && local && <div className="absolute cursor-move border-2 border-blue-400 bg-blue-200/10 shadow-[0_0_0_9999px_rgba(0,0,0,.14)]"
      style={{ left: selection.x, top: selection.y, width: selection.width, height: selection.height }}
      onPointerDown={event => begin(event, "move", selection)} onPointerMove={move} onPointerUp={end}>
      <span className="absolute -right-1 -bottom-1 size-3 cursor-nwse-resize rounded-sm bg-blue-500 ring-2 ring-white"
        onPointerDown={event => begin(event, "resize", selection)} onPointerMove={move} onPointerUp={end} />
      {paired && result.lines.map((line, index) => <div key={index}
        className={`absolute rounded-sm border ${activeLine === index ? "border-sky-300 bg-sky-300/20" : "border-transparent hover:border-sky-300/70 hover:bg-sky-300/10"}`}
        style={{ left: line.x, top: line.y, width: Math.max(12, line.width), height: Math.max(12, line.height) }}
        onPointerDown={event => event.stopPropagation()}
        onPointerEnter={() => setActiveLine(index)} onClick={event => { event.stopPropagation(); setActiveLine(index); }} />)}
      {showInline && result.lines.map((line, index) => (!autoInline && index !== activeLine ? null :
        <div key={index} className="pointer-events-none absolute z-10 max-w-[min(480px,90vw)] whitespace-pre-wrap rounded-md bg-slate-950/95 px-2 py-1 text-sm leading-[19px] text-white shadow-lg"
          style={{ left: Math.max(0, line.x), top: line.y + line.height + 4, minWidth: Math.min(selection.width, 100) }}>
          {result.translations[index]}
        </div>))}
      {!showPanel && !showInline && <div style={{ left: Math.max(0, -local.x), maxWidth: Math.min(600, display.width - Math.max(0, local.x)),
          ...(local.y + local.height + 85 > display.height && local.y > 85 ? { bottom: "100%", marginBottom: 8 } : { top: "100%", marginTop: 8 }) }}
        className="absolute w-max whitespace-pre-wrap text-sm font-semibold text-white [text-shadow:0_2px_7px_rgba(0,0,0,.9)]"
        onPointerDown={event => event.stopPropagation()}>
        {result.original && (result.show_original || !result.translation) && <p>{result.original}</p>}
        {result.translation && <p className="mt-1">{result.translation}</p>}
      </div>}
      <div className="absolute flex h-7 w-[68px] items-center gap-1" style={actionPosition(local, display.width, display.height)} onPointerDown={event => event.stopPropagation()}>
        <button type="button" disabled={!result.original} className="h-7 flex-1 rounded-md bg-slate-800/95 text-sm text-white disabled:opacity-50"
          onClick={event => { event.stopPropagation(); void close(true); }}>√</button>
        <button type="button" className="h-7 flex-1 rounded-md bg-slate-800/95 text-sm text-white"
          onClick={event => { event.stopPropagation(); void close(false); }}>×</button>
      </div>
    </div>}
    {selection && result.translation && <button type="button" className="absolute z-20 rounded-full bg-slate-900/95 px-2.5 py-1 text-xs text-white shadow-md"
      style={{ left: Math.max(display.x, Math.min(display.x + display.width - 95, selection.x)), top: Math.max(display.y + 6, selection.y - 30) }}
      onPointerDown={event => event.stopPropagation()}
      onClick={event => { event.stopPropagation(); setLayout(showPanel ? "inline" : "panel"); }}>
      {showPanel ? "贴近原文" : "阅读区"}
    </button>}
    {panel && showPanel && <div className="absolute z-20 overflow-hidden rounded-xl border border-white/20 bg-slate-950/95 text-white shadow-xl"
      style={{ ...panel, left: display.x + panel.left, top: display.y + panel.top }}
      onPointerDown={event => event.stopPropagation()}>
      <div className="cursor-move border-b border-white/15 px-3 py-2 text-xs text-slate-300"
        onPointerDown={event => { event.stopPropagation(); panelDrag.current = { x: event.clientX, y: event.clientY, offset: panelOffset }; event.currentTarget.setPointerCapture(event.pointerId); }}
        onPointerMove={event => { if (panelDrag.current) setPanelOffset({ x: panelDrag.current.offset.x + event.clientX - panelDrag.current.x, y: panelDrag.current.offset.y + event.clientY - panelDrag.current.y }); }}
        onPointerUp={() => { panelDrag.current = null; }}>译文 · 拖动调整位置</div>
      <div className="max-h-[250px] overflow-y-auto px-3 py-2 text-sm leading-relaxed">
        {paired ? result.lines.map((line, index) => <div key={index} className={`rounded-md px-2 py-1.5 ${activeLine === index ? "bg-sky-400/20" : ""}`}
          onMouseEnter={() => setActiveLine(index)}>
          {result.show_original && <p className="mb-1 text-xs text-slate-400">{line.text}</p>}
          <p>{result.translations[index]}</p>
        </div>) : <p className="whitespace-pre-wrap">{result.translation}</p>}
      </div>
    </div>}
    {result.status && <span style={{ left: display.x + 16, top: display.y + display.height - 46, maxWidth: display.width - 32 }} className="absolute rounded-lg bg-slate-900/90 px-3 py-1.5 text-xs text-white">{result.status}</span>}
  </main>;
}
