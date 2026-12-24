<script setup lang="ts">
import {
  Check,
  Copy,
  Crop,
  Download,
  Grid,
  MoveUpRight,
  Pencil,
  RotateCcw,
  Send,
  Square,
  Type,
  Undo2,
  X,
} from 'lucide-vue-next'
import { computed, nextTick, onUnmounted, ref, watch } from 'vue'
import Button from '@/components/ui/Button.vue'
import { useI18n } from '@/lib/i18n'
import { cn } from '@/lib/utils'
import { useAppStore } from '@/stores/app'

type EditorTool = 'rect' | 'arrow' | 'brush' | 'mosaic' | 'text' | 'crop'

interface Snapshot {
  width: number
  height: number
  data: ImageData
}

interface CropRect {
  x: number
  y: number
  w: number
  h: number
}

const store = useAppStore()
const { t } = useI18n()

const canvasRef = ref<HTMLCanvasElement | null>(null)
const textInputRef = ref<HTMLInputElement | null>(null)

const tool = ref<EditorTool>('rect')
const color = ref('#ef4444')
const strokeLevel = ref<'sm' | 'md' | 'lg'>('md')
const history = ref<Snapshot[]>([])
const imgDimensions = ref({ w: 0, h: 0 })

const isDrawing = ref(false)
const startPt = ref({ x: 0, y: 0 })
const preStrokeSnapshot = ref<ImageData | null>(null)
const cropRect = ref<CropRect | null>(null)
const mosaicVisited = new Set<string>()

const textOverlay = ref<{
  visible: boolean
  canvasX: number
  canvasY: number
  cssX: number
  cssY: number
  value: string
}>({
  visible: false,
  canvasX: 0,
  canvasY: 0,
  cssX: 0,
  cssY: 0,
  value: '',
})

let originalSnapshot: Snapshot | null = null
let activeShotName = 'screenshot.png'

const colors = ['#ef4444', '#f59e0b', '#10b981', '#3b82f6', '#ffffff', '#111827']

const tools: Array<{
  id: EditorTool
  labelKey:
    | 'editorToolRect'
    | 'editorToolArrow'
    | 'editorToolBrush'
    | 'editorToolMosaic'
    | 'editorToolText'
    | 'editorToolCrop'
  icon: unknown
}> = [
  { id: 'rect', labelKey: 'editorToolRect', icon: Square },
  { id: 'arrow', labelKey: 'editorToolArrow', icon: MoveUpRight },
  { id: 'brush', labelKey: 'editorToolBrush', icon: Pencil },
  { id: 'mosaic', labelKey: 'editorToolMosaic', icon: Grid },
  { id: 'text', labelKey: 'editorToolText', icon: Type },
  { id: 'crop', labelKey: 'editorToolCrop', icon: Crop },
]

const scaledStrokeWidth = computed(() => {
  const base = strokeLevel.value === 'sm' ? 2.5 : strokeLevel.value === 'lg' ? 7 : 4
  const factor = Math.max(1, Math.min(2.5, Math.max(imgDimensions.value.w, imgDimensions.value.h) / 1100))
  return base * factor
})

const mosaicBlockSize = computed(() => {
  const base = strokeLevel.value === 'sm' ? 10 : strokeLevel.value === 'lg' ? 22 : 15
  const factor = Math.max(1, Math.min(2, imgDimensions.value.w / 1200))
  return Math.round(base * factor)
})

const canUndo = computed(() => history.value.length > 0)

function getCtx(): CanvasRenderingContext2D | null {
  return canvasRef.value?.getContext('2d', { willReadFrequently: true }) ?? null
}

function captureSnapshot(): Snapshot | null {
  const canvas = canvasRef.value
  const ctx = getCtx()
  if (!canvas || !ctx) return null
  return {
    width: canvas.width,
    height: canvas.height,
    data: ctx.getImageData(0, 0, canvas.width, canvas.height),
  }
}

function restoreSnapshot(snap: Snapshot) {
  const canvas = canvasRef.value
  const ctx = getCtx()
  if (!canvas || !ctx) return
  canvas.width = snap.width
  canvas.height = snap.height
  imgDimensions.value = { w: snap.width, h: snap.height }
  ctx.putImageData(snap.data, 0, 0)
}

function pushUndo(snap?: Snapshot | null) {
  const s = snap ?? captureSnapshot()
  if (!s) return
  history.value.push(s)
  if (history.value.length > 30) {
    history.value.shift()
  }
}

function undo() {
  if (cropRect.value) {
    cancelCrop()
    return
  }
  const prev = history.value.pop()
  if (prev) {
    restoreSnapshot(prev)
  }
}

function resetToOriginal() {
  if (!originalSnapshot) return
  pushUndo()
  cropRect.value = null
  restoreSnapshot(originalSnapshot)
}

async function loadImage(dataUrl: string, fileName: string) {
  activeShotName = fileName
  history.value = []
  cropRect.value = null
  textOverlay.value.visible = false
  tool.value = 'rect'

  const img = new Image()
  await new Promise<void>((resolve, reject) => {
    img.onload = () => resolve()
    img.onerror = () => reject(new Error('Failed to load screenshot'))
    img.src = dataUrl
  })
  await nextTick()
  const canvas = canvasRef.value
  const ctx = getCtx()
  if (!canvas || !ctx) return
  canvas.width = img.naturalWidth
  canvas.height = img.naturalHeight
  imgDimensions.value = { w: img.naturalWidth, h: img.naturalHeight }
  ctx.drawImage(img, 0, 0)
  originalSnapshot = captureSnapshot()
}

function getCanvasCoords(e: PointerEvent | MouseEvent) {
  const canvas = canvasRef.value
  if (!canvas) return { x: 0, y: 0, cssX: 0, cssY: 0 }
  const rect = canvas.getBoundingClientRect()
  const cssX = e.clientX - rect.left
  const cssY = e.clientY - rect.top
  const x = (cssX * canvas.width) / rect.width
  const y = (cssY * canvas.height) / rect.height
  return {
    x: Math.max(0, Math.min(canvas.width, x)),
    y: Math.max(0, Math.min(canvas.height, y)),
    cssX,
    cssY,
  }
}

function drawArrow(
  ctx: CanvasRenderingContext2D,
  x1: number,
  y1: number,
  x2: number,
  y2: number,
  width: number,
  strokeColor: string,
) {
  const headLen = Math.max(12, width * 3.8)
  const angle = Math.atan2(y2 - y1, x2 - x1)
  ctx.save()
  ctx.strokeStyle = strokeColor
  ctx.fillStyle = strokeColor
  ctx.lineWidth = width
  ctx.lineCap = 'round'
  ctx.lineJoin = 'round'

  ctx.beginPath()
  ctx.moveTo(x1, y1)
  ctx.lineTo(x2 - headLen * 0.55 * Math.cos(angle), y2 - headLen * 0.55 * Math.sin(angle))
  ctx.stroke()

  ctx.beginPath()
  ctx.moveTo(x2, y2)
  ctx.lineTo(
    x2 - headLen * Math.cos(angle - Math.PI / 6),
    y2 - headLen * Math.sin(angle - Math.PI / 6),
  )
  ctx.lineTo(
    x2 - headLen * Math.cos(angle + Math.PI / 6),
    y2 - headLen * Math.sin(angle + Math.PI / 6),
  )
  ctx.closePath()
  ctx.fill()
  ctx.restore()
}

function paintMosaicAt(ctx: CanvasRenderingContext2D, source: ImageData, cx: number, cy: number) {
  const block = mosaicBlockSize.value
  const radius = Math.max(block * 1.4, scaledStrokeWidth.value * 5)
  const minBx = Math.max(0, Math.floor((cx - radius) / block))
  const maxBx = Math.min(Math.floor((source.width - 1) / block), Math.floor((cx + radius) / block))
  const minBy = Math.max(0, Math.floor((cy - radius) / block))
  const maxBy = Math.min(Math.floor((source.height - 1) / block), Math.floor((cy + radius) / block))

  for (let by = minBy; by <= maxBy; by++) {
    for (let bx = minBx; bx <= maxBx; bx++) {
      const key = `${bx},${by}`
      if (mosaicVisited.has(key)) continue
      mosaicVisited.add(key)

      const px = bx * block
      const py = by * block
      const bw = Math.min(block, source.width - px)
      const bh = Math.min(block, source.height - py)

      let r = 0
      let g = 0
      let b = 0
      let count = 0
      for (let yy = py; yy < py + bh; yy++) {
        for (let xx = px; xx < px + bw; xx++) {
          const idx = (yy * source.width + xx) * 4
          r += source.data[idx]
          g += source.data[idx + 1]
          b += source.data[idx + 2]
          count++
        }
      }
      if (count > 0) {
        ctx.fillStyle = `rgb(${Math.round(r / count)},${Math.round(g / count)},${Math.round(b / count)})`
        ctx.fillRect(px, py, bw, bh)
      }
    }
  }
}

function drawCropOverlay(ctx: CanvasRenderingContext2D, rect: CropRect) {
  const cw = ctx.canvas.width
  const ch = ctx.canvas.height
  ctx.save()
  ctx.fillStyle = 'rgba(0, 0, 0, 0.52)'
  ctx.fillRect(0, 0, cw, rect.y)
  ctx.fillRect(0, rect.y + rect.h, cw, ch - (rect.y + rect.h))
  ctx.fillRect(0, rect.y, rect.x, rect.h)
  ctx.fillRect(rect.x + rect.w, rect.y, cw - (rect.x + rect.w), rect.h)

  ctx.strokeStyle = '#14b8a6'
  ctx.lineWidth = Math.max(2, cw / 500)
  ctx.strokeRect(rect.x, rect.y, rect.w, rect.h)

  // Dimension badge
  const label = `${Math.round(rect.w)} × ${Math.round(rect.h)}`
  const fontSize = Math.max(12, Math.round(cw / 68))
  ctx.font = `600 ${fontSize}px ui-monospace, monospace`
  const tw = ctx.measureText(label).width
  const padX = 8
  const bh = fontSize + 10
  const bx = rect.x
  const by = rect.y - bh - 6 >= 4 ? rect.y - bh - 6 : rect.y + 6
  ctx.fillStyle = 'rgba(15, 23, 22, 0.85)'
  ctx.fillRect(bx, by, tw + padX * 2, bh)
  ctx.fillStyle = '#ffffff'
  ctx.textBaseline = 'middle'
  ctx.fillText(label, bx + padX, by + bh / 2)
  ctx.restore()
}

function onPointerDown(e: PointerEvent) {
  if (e.button !== 0) return
  if (textOverlay.value.visible) {
    commitText()
    return
  }
  const canvas = canvasRef.value
  const ctx = getCtx()
  if (!canvas || !ctx) return

  const pt = getCanvasCoords(e)
  if (tool.value === 'text') {
    textOverlay.value = {
      visible: true,
      canvasX: pt.x,
      canvasY: pt.y,
      cssX: pt.cssX,
      cssY: pt.cssY,
      value: '',
    }
    void nextTick(() => textInputRef.value?.focus())
    return
  }

  canvas.setPointerCapture(e.pointerId)
  isDrawing.value = true
  startPt.value = { x: pt.x, y: pt.y }

  // If previous crop overlay was visible, clear it before starting a new crop drag
  if (tool.value === 'crop' && preStrokeSnapshot.value) {
    ctx.putImageData(preStrokeSnapshot.value, 0, 0)
  }

  preStrokeSnapshot.value = ctx.getImageData(0, 0, canvas.width, canvas.height)
  mosaicVisited.clear()

  if (tool.value === 'brush') {
    ctx.save()
    ctx.strokeStyle = color.value
    ctx.lineWidth = scaledStrokeWidth.value
    ctx.lineCap = 'round'
    ctx.lineJoin = 'round'
    ctx.beginPath()
    ctx.moveTo(pt.x, pt.y)
    ctx.lineTo(pt.x + 0.1, pt.y + 0.1)
    ctx.stroke()
    ctx.restore()
  } else if (tool.value === 'mosaic' && preStrokeSnapshot.value) {
    paintMosaicAt(ctx, preStrokeSnapshot.value, pt.x, pt.y)
  }
}

function onPointerMove(e: PointerEvent) {
  if (!isDrawing.value) return
  const canvas = canvasRef.value
  const ctx = getCtx()
  const base = preStrokeSnapshot.value
  if (!canvas || !ctx || !base) return

  const pt = getCanvasCoords(e)

  if (tool.value === 'brush') {
    ctx.save()
    ctx.strokeStyle = color.value
    ctx.lineWidth = scaledStrokeWidth.value
    ctx.lineCap = 'round'
    ctx.lineJoin = 'round'
    ctx.beginPath()
    ctx.moveTo(startPt.value.x, startPt.value.y)
    ctx.lineTo(pt.x, pt.y)
    ctx.stroke()
    ctx.restore()
    startPt.value = { x: pt.x, y: pt.y }
  } else if (tool.value === 'mosaic') {
    paintMosaicAt(ctx, base, pt.x, pt.y)
  } else if (tool.value === 'rect') {
    ctx.putImageData(base, 0, 0)
    const x = Math.min(startPt.value.x, pt.x)
    const y = Math.min(startPt.value.y, pt.y)
    const w = Math.abs(pt.x - startPt.value.x)
    const h = Math.abs(pt.y - startPt.value.y)
    ctx.save()
    ctx.strokeStyle = color.value
    ctx.lineWidth = scaledStrokeWidth.value
    ctx.strokeRect(x, y, w, h)
    ctx.restore()
  } else if (tool.value === 'arrow') {
    ctx.putImageData(base, 0, 0)
    drawArrow(ctx, startPt.value.x, startPt.value.y, pt.x, pt.y, scaledStrokeWidth.value, color.value)
  } else if (tool.value === 'crop') {
    ctx.putImageData(base, 0, 0)
    const rect: CropRect = {
      x: Math.min(startPt.value.x, pt.x),
      y: Math.min(startPt.value.y, pt.y),
      w: Math.abs(pt.x - startPt.value.x),
      h: Math.abs(pt.y - startPt.value.y),
    }
    if (rect.w > 4 && rect.h > 4) {
      cropRect.value = rect
      drawCropOverlay(ctx, rect)
    } else {
      cropRect.value = null
    }
  }
}

function onPointerUp(e: PointerEvent) {
  if (!isDrawing.value) return
  isDrawing.value = false
  canvasRef.value?.releasePointerCapture(e.pointerId)

  if (tool.value !== 'crop' && preStrokeSnapshot.value) {
    const canvas = canvasRef.value
    if (canvas) {
      pushUndo({
        width: canvas.width,
        height: canvas.height,
        data: preStrokeSnapshot.value,
      })
    }
    preStrokeSnapshot.value = null
  }
}

function applyCrop() {
  const rect = cropRect.value
  const canvas = canvasRef.value
  const ctx = getCtx()
  const base = preStrokeSnapshot.value
  if (!rect || !canvas || !ctx || !base || rect.w < 4 || rect.h < 4) {
    cancelCrop()
    return
  }

  // Restore unmasked image first so overlay isn't baked into cropped pixels
  ctx.putImageData(base, 0, 0)
  pushUndo({ width: canvas.width, height: canvas.height, data: base })

  const sx = Math.round(rect.x)
  const sy = Math.round(rect.y)
  const sw = Math.max(1, Math.round(rect.w))
  const sh = Math.max(1, Math.round(rect.h))
  const cropped = ctx.getImageData(sx, sy, sw, sh)
  canvas.width = sw
  canvas.height = sh
  imgDimensions.value = { w: sw, h: sh }
  ctx.putImageData(cropped, 0, 0)

  cropRect.value = null
  preStrokeSnapshot.value = null
}

function cancelCrop() {
  const ctx = getCtx()
  if (ctx && preStrokeSnapshot.value) {
    ctx.putImageData(preStrokeSnapshot.value, 0, 0)
  }
  cropRect.value = null
  preStrokeSnapshot.value = null
}

function commitText() {
  const ov = textOverlay.value
  if (!ov.visible) return
  const text = ov.value.trim()
  ov.visible = false
  ov.value = ''
  if (!text) return
  const canvas = canvasRef.value
  const ctx = getCtx()
  if (!canvas || !ctx) return
  pushUndo()

  const fontSize = Math.round(Math.max(18, scaledStrokeWidth.value * 5.8))
  ctx.save()
  ctx.font = `600 ${fontSize}px "HarmonyOS Sans SC", "PingFang SC", "Microsoft YaHei UI", sans-serif`
  ctx.textBaseline = 'top'
  ctx.lineWidth = Math.max(3, fontSize / 8)
  ctx.strokeStyle = color.value === '#111827' ? 'rgba(255,255,255,0.85)' : 'rgba(0,0,0,0.45)'
  ctx.strokeText(text, ov.canvasX, ov.canvasY)
  ctx.fillStyle = color.value
  ctx.fillText(text, ov.canvasX, ov.canvasY)
  ctx.restore()
}

function exportPngBlob(): Promise<{ blob: Blob; dataUrl: string } | null> {
  if (cropRect.value) applyCrop()
  if (textOverlay.value.visible) commitText()
  const canvas = canvasRef.value
  if (!canvas) return Promise.resolve(null)
  const dataUrl = canvas.toDataURL('image/png')
  return new Promise((resolve) => {
    canvas.toBlob((blob) => {
      if (!blob) resolve(null)
      else resolve({ blob, dataUrl })
    }, 'image/png')
  })
}

async function handleCopy() {
  const out = await exportPngBlob()
  if (!out) return
  try {
    await navigator.clipboard.write([new ClipboardItem({ 'image/png': out.blob })])
    store.showToast(t('editorCopied'), 'info', 2000)
  } catch (err) {
    store.showToast(err instanceof Error ? err.message : String(err), 'error')
  }
}

async function handleSave() {
  const out = await exportPngBlob()
  if (!out) return
  const a = document.createElement('a')
  a.href = out.dataUrl
  a.download = activeShotName
  a.click()
}

async function handleSend() {
  const out = await exportPngBlob()
  if (!out) return
  await store.sendEditedScreenshot(out.blob, activeShotName, out.dataUrl)
}

function handleCancel() {
  cancelCrop()
  textOverlay.value.visible = false
  store.closeScreenshotEditor()
}

function selectTool(next: EditorTool) {
  if (cropRect.value && next !== 'crop') {
    cancelCrop()
  }
  if (textOverlay.value.visible) {
    commitText()
  }
  tool.value = next
}

function onKeydown(e: KeyboardEvent) {
  if (!store.editingScreenshot) return
  if (textOverlay.value.visible) return
  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'z') {
    e.preventDefault()
    undo()
  } else if (e.key === 'Escape') {
    e.preventDefault()
    if (cropRect.value) cancelCrop()
    else handleCancel()
  } else if (e.key === 'Enter') {
    e.preventDefault()
    if (cropRect.value) applyCrop()
    else void handleSend()
  }
}

watch(
  () => store.editingScreenshot,
  (shot) => {
    if (shot) {
      window.addEventListener('keydown', onKeydown)
      void loadImage(shot.preview_data_url, shot.file_name)
    } else {
      window.removeEventListener('keydown', onKeydown)
    }
  },
)

onUnmounted(() => {
  window.removeEventListener('keydown', onKeydown)
})
</script>

<template>
  <div
    v-if="store.editingScreenshot"
    class="fixed inset-0 z-50 flex flex-col items-center justify-center bg-black/82 p-4 backdrop-blur-xs"
  >
    <!-- Top Info Bar -->
    <div class="mb-3 flex w-full max-w-5xl items-center justify-between text-white/90">
      <div class="flex items-center gap-2 text-xs font-medium">
        <span>{{ t('editorTitle') }}</span>
        <span class="rounded bg-white/15 px-1.5 py-0.5 font-mono text-[10px] tabular-nums">
          {{ imgDimensions.w }} × {{ imgDimensions.h }}
        </span>
      </div>
      <button
        type="button"
        class="flex h-8 w-8 items-center justify-center rounded-full bg-white/10 text-white hover:bg-white/20 cursor-pointer"
        @click="handleCancel"
      >
        <X class="h-4 w-4" />
      </button>
    </div>

    <!-- Canvas Viewport -->
    <div class="relative flex max-h-[72vh] max-w-[92vw] items-center justify-center overflow-hidden rounded-xl border border-white/15 bg-black shadow-2xl">
      <canvas
        ref="canvasRef"
        :class="
          cn(
            'block max-h-[72vh] max-w-[92vw] object-contain select-none touch-none',
            tool === 'text' ? 'cursor-text' : 'cursor-crosshair',
          )
        "
        @pointerdown="onPointerDown"
        @pointermove="onPointerMove"
        @pointerup="onPointerUp"
        @pointercancel="onPointerUp"
      />

      <!-- Inline Text Annotation Input -->
      <input
        v-if="textOverlay.visible"
        ref="textInputRef"
        v-model="textOverlay.value"
        type="text"
        :placeholder="t('editorTextPlaceholder')"
        :style="{
          left: `${textOverlay.cssX}px`,
          top: `${textOverlay.cssY}px`,
          color,
        }"
        class="absolute z-20 min-w-[140px] rounded border border-white/70 bg-black/55 px-2 py-0.5 text-sm font-semibold focus:outline-none"
        @keydown.enter.prevent="commitText"
        @keydown.esc.prevent="textOverlay.visible = false; textOverlay.value = ''"
        @blur="commitText"
      />
    </div>

    <!-- WeChat-style Bottom Floating Toolbar -->
    <div class="mt-3 flex flex-wrap items-center justify-center gap-2 rounded-2xl border border-white/15 bg-zinc-900/95 px-3 py-2 text-white shadow-xl">
      <!-- Tools -->
      <div class="flex items-center gap-0.5">
        <button
          v-for="item in tools"
          :key="item.id"
          type="button"
          :title="t(item.labelKey)"
          :class="
            cn(
              'flex h-8 w-8 items-center justify-center rounded-lg transition-colors cursor-pointer',
              tool === item.id ? 'bg-accent text-accent-foreground' : 'text-white/80 hover:bg-white/10 hover:text-white',
            )
          "
          @click="selectTool(item.id)"
        >
          <component :is="item.icon" class="h-4 w-4" />
        </button>
      </div>

      <!-- Crop Confirm/Cancel inline -->
      <template v-if="cropRect">
        <div class="h-5 w-px bg-white/15" />
        <div class="flex items-center gap-1">
          <Button size="sm" class="h-7 px-2.5 text-[11px]" @click="applyCrop">
            <Check class="h-3.5 w-3.5" />
            {{ t('editorCropApply') }}
          </Button>
          <Button
            variant="ghost"
            size="sm"
            class="h-7 px-2 text-[11px] text-white/80 hover:bg-white/10 hover:text-white"
            @click="cancelCrop"
          >
            {{ t('editorCropCancel') }}
          </Button>
        </div>
      </template>

      <div class="h-5 w-px bg-white/15" />

      <!-- Stroke size -->
      <div v-if="tool !== 'crop'" class="flex items-center gap-1">
        <button
          v-for="sz in (['sm', 'md', 'lg'] as const)"
          :key="sz"
          type="button"
          :class="
            cn(
              'flex h-7 w-7 items-center justify-center rounded-md text-[10px] font-medium cursor-pointer',
              strokeLevel === sz ? 'bg-white/20 text-white' : 'text-white/60 hover:bg-white/10',
            )
          "
          @click="strokeLevel = sz"
        >
          {{ sz === 'sm' ? t('editorSizeSm') : sz === 'md' ? t('editorSizeMd') : t('editorSizeLg') }}
        </button>
      </div>

      <!-- Color swatches -->
      <div v-if="tool !== 'crop' && tool !== 'mosaic'" class="flex items-center gap-1.5 px-1">
        <button
          v-for="c in colors"
          :key="c"
          type="button"
          :style="{ backgroundColor: c }"
          :class="
            cn(
              'h-4 w-4 rounded-full border border-white/30 transition-transform cursor-pointer',
              color === c && 'scale-125 ring-2 ring-accent',
            )
          "
          @click="color = c"
        />
      </div>

      <div class="h-5 w-px bg-white/15" />

      <!-- Undo / Reset -->
      <div class="flex items-center gap-0.5">
        <button
          type="button"
          :disabled="!canUndo"
          :title="`${t('editorUndo')} (Ctrl+Z)`"
          class="flex h-8 w-8 items-center justify-center rounded-lg text-white/80 hover:bg-white/10 disabled:opacity-35 cursor-pointer"
          @click="undo"
        >
          <Undo2 class="h-4 w-4" />
        </button>
        <button
          type="button"
          :title="t('editorReset')"
          class="flex h-8 w-8 items-center justify-center rounded-lg text-white/80 hover:bg-white/10 cursor-pointer"
          @click="resetToOriginal"
        >
          <RotateCcw class="h-4 w-4" />
        </button>
      </div>

      <div class="h-5 w-px bg-white/15" />

      <!-- Copy / Save / Cancel / Send -->
      <div class="flex items-center gap-1">
        <button
          type="button"
          :title="t('editorCopy')"
          class="flex h-8 w-8 items-center justify-center rounded-lg text-white/80 hover:bg-white/10 cursor-pointer"
          @click="handleCopy"
        >
          <Copy class="h-4 w-4" />
        </button>
        <button
          type="button"
          :title="t('editorSave')"
          class="flex h-8 w-8 items-center justify-center rounded-lg text-white/80 hover:bg-white/10 cursor-pointer"
          @click="handleSave"
        >
          <Download class="h-4 w-4" />
        </button>
        <Button
          variant="ghost"
          size="sm"
          class="h-8 text-white/80 hover:bg-white/10 hover:text-white"
          @click="handleCancel"
        >
          {{ t('cancel') }}
        </Button>
        <Button size="sm" class="h-8" @click="handleSend">
          <Send class="h-3.5 w-3.5" />
          {{ t('editorSend') }}
        </Button>
      </div>
    </div>
  </div>
</template>
