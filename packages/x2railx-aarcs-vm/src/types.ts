// SPDX-License-Identifier: AGPL-3.0-only

export type Obj = Record<string, any>
export type XY = [number, number]

export type ColorRef =
  | { $colorRef: 'line'; lineId: number }
  | { $colorRef: 'palette'; key: string }

export type GradientData = {
  line: [number, number, number, number]
  stops: [number, unknown][]
  radii?: [number, number]
}

export type FontSpec =
  | string
  | {
      font?: string
      fontSize?: number
      color?: string
    }

export type DrawOp = {
  g: any[][]
  clipBox?: [number, number, number, number] | null
  evenodd?: boolean
  gradient?: GradientData
  stroke: boolean
  color: unknown
  w: number
  cap: string
  join: string
  alpha: number
  dash?: number[]
  dashOffset?: number
  font?: FontSpec
  align?: string
  baseline?: string
  slot?: number
}

export type DrawingMeta = {
  noLeader?: boolean
  noStaName?: boolean
}

export type Drawing = {
  ops: DrawOp[]
  claimed?: number[]
  meta: DrawingMeta
  none: boolean
  losses?: string[]
  partial?: boolean
}

export type ParamOption = {
  value: string
  label: string
}

export type ParamDecl = {
  name: string
  label?: string
  type?: string
  scope?: string
  default?: number | string | boolean
  min?: number
  max?: number
  options?: ParamOption[]
}

export type StyleParam = {
  key: string
  label: string
  type: 'number' | 'color' | 'bool' | 'choice'
  default: number | string | boolean
  min?: number
  max?: number
  options?: ParamOption[]
  advanced?: boolean
  group?: string
  visibleWhen?: string
}

export type StyleLayer = Record<string, any> & {
  id?: string
  shape: string
  x: number | string
  y: number | string
  width: number | string
  height: number | string
  strokeWidth: number | string
  fill?: string
  stroke?: string
  fillMode?: string
  strokeMode?: string
  fillIndex?: number
  strokeIndex?: number
  radius?: number | string
  radiusMode?: string
  rotation?: number | string
  opacity?: number | string
  fontSize?: number | string
  font?: string
  codePathId?: number | string
  svg?: string
  when?: string
  repeat?: { over: string; count: number }
}

export type V2Style = {
  schema: 2
  name: string
  context: boolean
  clusterFallback: boolean
  params: StyleParam[]
  layers: StyleLayer[]
  clusterOrigin?: [string, string]
}

export type LabelPlacement = {
  id: number
  offset: [number, number]
  size: number
}

export type Binding = {
  id: number
  style: number
  params: Record<string, number | string | boolean>
  cluster: boolean
  noLeader: boolean
  noStaName?: boolean
  label?: LabelPlacement
}

export type Resource = {
  id: number
  name: string
  code: string
}
