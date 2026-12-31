/** 仅用于 src/replay 内纯函数单测的类型声明，避免把 bun 类型引入应用构建 */
declare module 'bun:test' {
  export function test(name: string, fn: () => void | Promise<void>): void;
  export const mock: {
    module(name: string, factory: () => Record<string, unknown>): void;
  };
}
