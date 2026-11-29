// 仅依赖通用 Node/Element 属性以支持无浏览器单测；DOM querySelectorAll 与 TreeWalker 均不跨 Shadow DOM 边界
export const TEXT_NODE = 3
export const ELEMENT_NODE = 1
export const DOCUMENT_FRAGMENT_NODE = 11

export function* iterateElementsDeep(root: Node): Generator<Element> {
  if (root.nodeType !== ELEMENT_NODE && root.nodeType !== DOCUMENT_FRAGMENT_NODE) return
  const all = Array.from((root as Element | DocumentFragment).querySelectorAll('*'))
  for (const el of all) {
    yield el
    const shadow = el.shadowRoot
    if (shadow && shadow.mode === 'open') {
      yield* iterateElementsDeep(shadow)
    }
  }
}

export function* iterateTextNodesDeep(root: Node): Generator<Text> {
  for (const child of Array.from(root.childNodes)) {
    if (child.nodeType === TEXT_NODE) {
      yield child as Text
    } else if (child.nodeType === ELEMENT_NODE) {
      yield* iterateTextNodesDeep(child)
      const shadow = (child as Element).shadowRoot
      if (shadow && shadow.mode === 'open') {
        yield* iterateTextNodesDeep(shadow)
      }
    }
  }
}
