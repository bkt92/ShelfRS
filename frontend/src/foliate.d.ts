declare module '../vendor/foliate-js/view.js' {
  export interface FoliateSearchMatch {
    cfi: string;
    excerpt?: { pre?: string; match?: string; post?: string };
  }
  export interface FoliateSearchResult {
    label?: string;
    subitems?: FoliateSearchMatch[];
    progress?: number;
  }
  export interface FoliateTTS {
    start: () => string | undefined;
    next: (paused?: boolean) => string | undefined;
    prev: (paused?: boolean) => string | undefined;
    resume: () => string | undefined;
    from: (range: Range) => string | undefined;
  }
  export interface FoliateViewElement extends HTMLElement {
    book: {
      metadata?: { title?: string; author?: unknown };
      toc?: Array<{ label: string; href: string; subitems?: Array<unknown> }>;
      dir?: string;
      resolveHref?: (href: string) => { index: number; anchor: (doc: Document) => Element | Range } | Promise<{ index: number; anchor: (doc: Document) => Element | Range }>;
    };
    history: {
      canGoBack: boolean;
      canGoForward: boolean;
      back: () => void;
      forward: () => void;
    };
    renderer: {
      setStyles?: (css: string) => void;
      setAttribute: (name: string, value: string) => void;
      getContents?: () => Array<{ doc: Document; index: number; overlayer?: unknown }>;
      next?: () => void;
      prev?: () => void;
    };
    tts?: FoliateTTS;
    open: (file: File | string) => Promise<void>;
    init: (opts?: { lastLocation?: string; showTextStart?: boolean }) => Promise<void>;
    prev: (distance?: number) => Promise<void>;
    next: (distance?: number) => Promise<void>;
    goLeft: () => Promise<void>;
    goRight: () => Promise<void>;
    goTo: (target: string | number) => Promise<unknown>;
    goToFraction: (fraction: number) => Promise<void>;
    getCFI: (index: number, range: Range) => string;
    addAnnotation: (annotation: { value: string; color?: string; style?: string }, remove?: boolean) => Promise<unknown>;
    deleteAnnotation: (annotation: { value: string }) => Promise<unknown>;
    initTTS: (granularity?: 'word' | 'sentence', nodeFilter?: (node: Node) => number, highlighter?: (range: Range) => void) => Promise<void>;
    search: (opts: { query: string; matchCase?: boolean; wholeWords?: boolean }) => AsyncGenerator<FoliateSearchResult | 'done'>;
    clearSearch: () => void;
    close: () => void;
  }
}

declare module '../vendor/foliate-js/overlayer.js' {
  export class Overlayer {
    static highlight: (rects: DOMRectList, options?: { color?: string }) => SVGElement;
    static underline: (rects: DOMRectList, options?: { color?: string; width?: number }) => SVGElement;
  }
}

declare module '../vendor/foliate-js/footnotes.js' {
  export class FootnoteHandler extends EventTarget {
    detectFootnotes: boolean;
    handle: (book: unknown, e: Event) => unknown;
  }
}
