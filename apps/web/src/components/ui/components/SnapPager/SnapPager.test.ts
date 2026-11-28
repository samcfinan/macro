import { describe, expect, it, vi } from 'vitest';
import { createSnapPager } from './SnapPager';

// A 1440px desktop window leaves the calendar pager this wide. CSS places
// page N at N times this width, while clientWidth rounds it to 1021.
const WIDTH = 1021.484375;

function fractionalViewport() {
  const viewport = document.createElement('div');
  Object.defineProperty(viewport, 'clientWidth', { value: Math.round(WIDTH) });
  viewport.getBoundingClientRect = () => new DOMRect(0, 0, WIDTH, 800);
  return viewport;
}

function phoneViewport(width = 340) {
  const viewport = document.createElement('div');
  Object.defineProperty(viewport, 'clientWidth', { value: width });
  viewport.getBoundingClientRect = () => new DOMRect(46, 0, width, 700);
  viewport.scrollTo = (options?: ScrollToOptions | number) => {
    if (typeof options === 'object' && options.left !== undefined) {
      viewport.scrollLeft = options.left;
    }
  };
  return viewport;
}

function createTouch(
  target: EventTarget,
  clientX: number,
  clientY: number,
  identifier = 1
) {
  return {
    identifier,
    target,
    clientX,
    clientY,
    screenX: clientX,
    screenY: clientY,
    pageX: clientX,
    pageY: clientY,
    radiusX: 0,
    radiusY: 0,
    rotationAngle: 0,
    force: 1,
  } as Touch;
}

function dispatchTouch(
  target: EventTarget,
  type: 'touchstart' | 'touchmove' | 'touchend' | 'touchcancel',
  touches: Touch[],
  changedTouches: Touch[] = touches,
  timeStamp?: number
) {
  const event = new Event(type, { bubbles: true, cancelable: true });
  Object.defineProperty(event, 'touches', { value: touches });
  Object.defineProperty(event, 'changedTouches', { value: changedTouches });
  if (timeStamp !== undefined) {
    Object.defineProperty(event, 'timeStamp', { value: timeStamp });
  }
  target.dispatchEvent(event);
}

describe('SnapPager at a fractional viewport width', () => {
  it('scrolls to the offset where CSS lays out each page', () => {
    const viewport = fractionalViewport();
    const pager = createSnapPager();
    const detach = pager.attachViewport(viewport);
    try {
      expect(viewport.scrollLeft).toBeCloseTo(1000 * WIDTH, 3);
      pager.next();
      expect(pager.position()).toBe(1);
      expect(viewport.scrollLeft).toBeCloseTo(1001 * WIDTH, 3);
      pager.reset();
      expect(viewport.scrollLeft).toBeCloseTo(1000 * WIDTH, 3);
    } finally {
      detach();
    }
  });

  it('reads the page under a native scroll offset', () => {
    const viewport = fractionalViewport();
    const pager = createSnapPager();
    const detach = pager.attachViewport(viewport);
    try {
      viewport.scrollLeft = 1002 * WIDTH;
      viewport.dispatchEvent(new Event('scroll'));
      expect(pager.position()).toBe(2);
      expect(pager.fractionalPosition()).toBeCloseTo(2, 6);
    } finally {
      detach();
    }
  });
});

describe('SnapPager touch swipe fallback', () => {
  it('advances and rewinds when a nested vertical scroller traps horizontal touch chaining', () => {
    vi.useFakeTimers();
    const viewport = phoneViewport(340);
    const scroller = document.createElement('div');
    scroller.style.overflowY = 'scroll';
    Object.defineProperty(scroller, 'scrollHeight', { value: 1500 });
    Object.defineProperty(scroller, 'clientHeight', { value: 600 });
    const cell = document.createElement('div');
    scroller.appendChild(cell);
    viewport.appendChild(scroller);

    const pager = createSnapPager();
    const detach = pager.attachViewport(viewport);
    try {
      // Swipe left on the time-grid body without native scrollLeft moving.
      dispatchTouch(cell, 'touchstart', [createTouch(cell, 280, 320)]);
      dispatchTouch(cell, 'touchmove', [createTouch(cell, 240, 324)]);
      dispatchTouch(cell, 'touchmove', [createTouch(cell, 180, 328)]);
      dispatchTouch(window, 'touchend', [], [createTouch(cell, 180, 328)]);
      vi.advanceTimersByTime(400);
      expect(pager.position()).toBe(1);

      // Swipe right to return to the previous week.
      dispatchTouch(cell, 'touchstart', [createTouch(cell, 100, 320)]);
      dispatchTouch(cell, 'touchmove', [createTouch(cell, 150, 324)]);
      dispatchTouch(cell, 'touchmove', [createTouch(cell, 220, 326)]);
      dispatchTouch(window, 'touchend', [], [createTouch(cell, 220, 326)]);
      vi.advanceTimersByTime(400);
      expect(pager.position()).toBe(0);
    } finally {
      detach();
      vi.useRealTimers();
    }
  });

  it('does not double-step when native horizontal scrolling already moved the viewport', () => {
    vi.useFakeTimers();
    const viewport = phoneViewport(340);
    const header = document.createElement('div');
    viewport.appendChild(header);

    const pager = createSnapPager();
    const detach = pager.attachViewport(viewport);
    try {
      const origin = viewport.scrollLeft;
      dispatchTouch(header, 'touchstart', [createTouch(header, 280, 40)]);
      viewport.scrollLeft = origin + 340;
      viewport.dispatchEvent(new Event('scroll'));
      dispatchTouch(header, 'touchmove', [createTouch(header, 160, 40)]);
      dispatchTouch(window, 'touchend', [], [createTouch(header, 160, 40)]);
      vi.advanceTimersByTime(400);
      expect(pager.position()).toBe(1);
    } finally {
      detach();
      vi.useRealTimers();
    }
  });

  it('ignores vertical scrolling, edge swipes, resize handles, locked state, and cancelled touches', () => {
    vi.useFakeTimers();
    const viewport = phoneViewport(340);
    const scroller = document.createElement('div');
    scroller.style.overflowY = 'scroll';
    Object.defineProperty(scroller, 'scrollHeight', { value: 1500 });
    Object.defineProperty(scroller, 'clientHeight', { value: 600 });
    const resizer = document.createElement('div');
    resizer.className = 'fc-event-resizer';
    scroller.appendChild(resizer);
    viewport.appendChild(scroller);

    const pager = createSnapPager();
    const detach = pager.attachViewport(viewport);
    try {
      // Predominantly vertical scroll.
      dispatchTouch(scroller, 'touchstart', [createTouch(scroller, 200, 300)]);
      dispatchTouch(scroller, 'touchmove', [createTouch(scroller, 180, 440)]);
      dispatchTouch(window, 'touchend', [], [createTouch(scroller, 180, 440)]);
      vi.advanceTimersByTime(400);
      expect(pager.position()).toBe(0);

      // Left-edge swipe (iOS back gesture zone, <= 40px).
      dispatchTouch(scroller, 'touchstart', [createTouch(scroller, 35, 300)]);
      dispatchTouch(scroller, 'touchmove', [createTouch(scroller, 160, 300)]);
      dispatchTouch(window, 'touchend', [], [createTouch(scroller, 160, 300)]);
      vi.advanceTimersByTime(400);
      expect(pager.position()).toBe(0);

      // Event resize handle drag.
      dispatchTouch(resizer, 'touchstart', [createTouch(resizer, 260, 300)]);
      dispatchTouch(resizer, 'touchmove', [createTouch(resizer, 140, 300)]);
      dispatchTouch(window, 'touchend', [], [createTouch(resizer, 140, 300)]);
      vi.advanceTimersByTime(400);
      expect(pager.position()).toBe(0);

      // Locked mid-gesture (e.g., FullCalendar long-press event drag).
      dispatchTouch(scroller, 'touchstart', [createTouch(scroller, 260, 300)]);
      pager.setLocked(true);
      dispatchTouch(scroller, 'touchmove', [createTouch(scroller, 140, 300)]);
      dispatchTouch(window, 'touchend', [], [createTouch(scroller, 140, 300)]);
      pager.setLocked(false);
      vi.advanceTimersByTime(400);
      expect(pager.position()).toBe(0);

      // Multi-touch gesture (e.g., pinch).
      dispatchTouch(scroller, 'touchstart', [createTouch(scroller, 260, 300)]);
      dispatchTouch(scroller, 'touchmove', [
        createTouch(scroller, 140, 300, 1),
        createTouch(scroller, 200, 300, 2),
      ]);
      dispatchTouch(window, 'touchend', [], [createTouch(scroller, 140, 300)]);
      vi.advanceTimersByTime(400);
      expect(pager.position()).toBe(0);

      // Sub-threshold slow drag.
      dispatchTouch(
        scroller,
        'touchstart',
        [createTouch(scroller, 260, 300)],
        undefined,
        100
      );
      dispatchTouch(
        scroller,
        'touchmove',
        [createTouch(scroller, 240, 300)],
        undefined,
        300
      );
      dispatchTouch(
        window,
        'touchend',
        [],
        [createTouch(scroller, 240, 300)],
        350
      );
      vi.advanceTimersByTime(400);
      expect(pager.position()).toBe(0);

      // Diagonal drag at scroll boundary whose overall displacement is vertical.
      dispatchTouch(scroller, 'touchstart', [createTouch(scroller, 260, 300)]);
      dispatchTouch(scroller, 'touchmove', [createTouch(scroller, 245, 302)]);
      dispatchTouch(scroller, 'touchmove', [createTouch(scroller, 200, 420)]);
      dispatchTouch(window, 'touchend', [], [createTouch(scroller, 200, 420)]);
      vi.advanceTimersByTime(400);
      expect(pager.position()).toBe(0);

      // Cancelled touch.
      dispatchTouch(scroller, 'touchstart', [createTouch(scroller, 260, 300)]);
      dispatchTouch(scroller, 'touchmove', [createTouch(scroller, 140, 300)]);
      dispatchTouch(
        window,
        'touchcancel',
        [],
        [createTouch(scroller, 140, 300)]
      );
      vi.advanceTimersByTime(400);
      expect(pager.position()).toBe(0);
    } finally {
      detach();
      vi.useRealTimers();
    }
  });

  it('commits a fast flick by velocity and respects Text targets in vertical or horizontal scrollers', () => {
    vi.useFakeTimers();
    const viewport = phoneViewport(340);
    const scroller = document.createElement('div');
    scroller.style.overflowY = 'scroll';
    Object.defineProperty(scroller, 'scrollHeight', { value: 1500 });
    Object.defineProperty(scroller, 'clientHeight', { value: 600 });
    const label = document.createElement('span');
    const textNode = document.createTextNode('Standup');
    label.appendChild(textNode);
    scroller.appendChild(label);
    viewport.appendChild(scroller);

    const horizontalChild = document.createElement('div');
    horizontalChild.style.overflowX = 'auto';
    Object.defineProperty(horizontalChild, 'scrollWidth', { value: 800 });
    Object.defineProperty(horizontalChild, 'clientWidth', { value: 300 });
    viewport.appendChild(horizontalChild);

    const pager = createSnapPager();
    const detach = pager.attachViewport(viewport);
    try {
      // Quick flick after a brief hold (distance 36px < 61px activation, velocity 0.9px/ms).
      dispatchTouch(
        textNode,
        'touchstart',
        [createTouch(textNode, 240, 300)],
        undefined,
        100
      );
      dispatchTouch(
        textNode,
        'touchmove',
        [createTouch(textNode, 224, 301)],
        undefined,
        260
      );
      dispatchTouch(
        window,
        'touchend',
        [],
        [createTouch(textNode, 204, 302)],
        300
      );
      vi.advanceTimersByTime(400);
      expect(pager.position()).toBe(1);

      // Text target inside vertical scroller that actually scrolled vertically does not page.
      dispatchTouch(textNode, 'touchstart', [createTouch(textNode, 260, 300)]);
      dispatchTouch(textNode, 'touchmove', [createTouch(textNode, 245, 302)]);
      scroller.scrollTop = 90;
      dispatchTouch(textNode, 'touchmove', [createTouch(textNode, 180, 320)]);
      dispatchTouch(window, 'touchend', [], [createTouch(textNode, 180, 320)]);
      vi.advanceTimersByTime(400);
      expect(pager.position()).toBe(1);

      // Nested horizontal scroller is left alone.
      dispatchTouch(horizontalChild, 'touchstart', [
        createTouch(horizontalChild, 260, 300),
      ]);
      dispatchTouch(horizontalChild, 'touchmove', [
        createTouch(horizontalChild, 120, 300),
      ]);
      dispatchTouch(
        window,
        'touchend',
        [],
        [createTouch(horizontalChild, 120, 300)]
      );
      vi.advanceTimersByTime(400);
      expect(pager.position()).toBe(1);
    } finally {
      detach();
      vi.useRealTimers();
    }
  });
});
