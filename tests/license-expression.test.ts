import { test } from 'bun:test';
import { spawnSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';

/**
 * C-01/C-07/F-01/F-02 负例与口径回归：真实执行 PowerShell 求值模块（pwsh 子进程），不是逻辑复刻。
 * scripts/license-web.ps1 的许可判定即调用同一模块，测试结论直接约束闸门行为。
 */

const MODULE_PATH = join(import.meta.dir, '..', 'scripts', 'license-expression.psm1');

// F-08：allow/forbidden/unrecognized 口径单一事实来源是 config/web-licenses.json，
// 测试运行时直接读取，不再复制清单（消除两处口径漂移的风险）；仅边界用例保留局部参数。
const CONFIG_PATH = join(import.meta.dir, '..', 'config', 'web-licenses.json');
const config = JSON.parse(readFileSync(CONFIG_PATH, 'utf8')) as {
  allow: string[];
  forbidden: { prefixes: string[] };
  unrecognized: string[];
};
const ALLOW = config.allow;
const FORBIDDEN = config.forbidden.prefixes;
const UNRECOGNIZED = config.unrecognized;

type CaseResult = { Expression: string; Pass: boolean; Reason: string };

/** 用与 config/web-licenses.json 相同口径的 allow/forbidden/unrecognized 实测一批表达式 */
function evaluateAll(expressions: string[]): CaseResult[] {
  const psList = expressions.map((expr) => `'${expr.replace(/'/g, "''")}'`);
  const script = [
    "$ErrorActionPreference = 'Stop'",
    `Import-Module '${MODULE_PATH.replace(/'/g, "''")}' -Force`,
    `$cases = @(${psList.join(',')})`,
    '$out = foreach ($c in $cases) {',
    '  $r = Test-LicenseExpression -Expression $c ' +
      `-Allow @(${ALLOW.map((item) => `'${item}'`).join(',')}) ` +
      `-ForbiddenPrefixes @(${FORBIDDEN.map((item) => `'${item}'`).join(',')}) ` +
      `-Unrecognized @(${UNRECOGNIZED.map((item) => `'${item}'`).join(',')})`,
    '  [pscustomobject]@{ Expression = $c; Pass = $r.Pass; Reason = $r.Reason }',
    '}',
    '$out | ConvertTo-Json -Depth 3',
  ].join('; ');
  const result = spawnSync('pwsh', ['-NoLogo', '-NoProfile', '-Command', script], {
    encoding: 'utf8',
    timeout: 60_000,
  });
  if (result.error) throw new Error(`pwsh 执行失败：${String(result.error)}`);
  if (result.status !== 0) {
    throw new Error(`pwsh 退出码 ${result.status}：${result.stderr}`);
  }
  const parsed = JSON.parse(result.stdout) as CaseResult | CaseResult[];
  return Array.isArray(parsed) ? parsed : [parsed];
}

function assertResults(cases: readonly (readonly [string, boolean, string])[]): void {
  const results = evaluateAll(cases.map(([expr]) => expr));
  if (results.length !== cases.length) {
    throw new Error(`应返回 ${cases.length} 条结果，实际 ${results.length}`);
  }

  for (let i = 0; i < cases.length; i += 1) {
    const [expr, expectPass, reasonSnippet] = cases[i];
    const actual = results[i];
    if (!actual) throw new Error(`第 ${i + 1} 条结果缺失：${expr}`);
    if (actual.Expression !== expr) {
      throw new Error(`结果与用例错位：期望「${expr}」，实际「${actual.Expression}」`);
    }
    if (actual.Pass !== expectPass) {
      throw new Error(
        `「${expr}」${expectPass ? '应放行' : '应拒绝'}，实际 ${actual.Pass ? '放行' : '拒绝'}（${actual.Reason}）`,
      );
    }
    if (!expectPass && reasonSnippet && !actual.Reason.includes(reasonSnippet)) {
      throw new Error(`「${expr}」拒绝原因应包含「${reasonSnippet}」，实际：${actual.Reason}`);
    }
  }
}

test('license 表达式求值（pwsh 实测）：括号保留、forbidden 硬拒绝、OR 口径', () => {
  const cases = [
    // [表达式, 是否应放行, 失败原因应包含的关键字（拒时）]
    ['MIT', true, ''],
    ['MIT OR (Apache-2.0 AND ISC)', true, ''], // C-01 正例：OR 任一分支通过即通过
    ['Apache-2.0 AND (ISC OR MIT)', true, ''], // AND 全部分支通过、括号内 OR 正常
    ['MIT AND (ISC OR Apache-2.0)', true, ''],
    ['MIT OR UNKNOWN', true, ''], // C-07 口径：未登记分支可被允许分支兜底（OR 最宽松）
    ['MIT AND GPL-3.0-or-later', false, '禁止许可'], // 无括号回归负例
    ['UNLICENSED', false, '未识别'],
    ['Made-Up-License', false, '未登记'],
    // C-01 负例：含 copyleft 分支的括号表达式必须被拒（修复前被放行）
    ['MIT AND (GPL-3.0-only OR MIT)', false, '禁止许可'],
    ['(GPL-3.0-only OR ISC) AND (GPL-2.0-only OR MIT)', false, '禁止许可'],
    ['(MIT OR GPL-3.0-only) AND GPL-2.0-only', false, '禁止许可'], // 剥括号绕过形态
    ['Apache-2.0 AND (GPL-3.0-only OR MIT)', false, '禁止许可'],
  ] as const;

  assertResults(cases);
});

test('license 空串/纯空白表达式（F-01）：走「许可缺失」失败路径，而非绑定崩溃', () => {
  const cases = [
    ['', false, '许可缺失'],
    ['   ', false, '许可缺失'],
    ['\t \n', false, '许可缺失'],
  ] as const;

  assertResults(cases);
});

test('license 多层括号剥离（F-02）：剥到叶子，但整体非单括号包裹时不剥', () => {
  const cases = [
    ['((MIT))', true, ''], // 双层括号应剥到叶子 MIT 放行（修复前误拒「未登记」）
    ['MIT AND (((ISC)))', true, ''], // 分支内多层括号同样剥到叶子
    ['(MIT) AND (ISC)', true, ''], // 关键回归：整体非单括号包裹，绝不能剥顶层（吞掉 AND/OR）
    ['(MIT) OR (ISC)', true, ''],
    ['((GPL-3.0-only)) OR MIT', false, '禁止许可'], // 双层括号也逃不过 forbidden 预扫描
    ['(Made-Up)', false, '未登记'],
  ] as const;

  assertResults(cases);
});

test('license allow/unrecognized 叶子大小写敏感（F-06）：mit/Unknown 不按规范大小写即不放行', () => {
  const cases = [
    ['mit', false, '未登记'], // SPDX 标识符按规范区分大小写，小写不在 allow 内
    ['isc', false, '未登记'],
    ['unlicensed', false, '未登记'], // unrecognized 同样大小写敏感，非 UNLICENSED 原文即未登记
    // 红线保持宽松（OrdinalIgnoreCase，宁过勿漏）：gpl- 前缀任意大小写均命中 forbidden
    ['gpl-3.0-only', false, '禁止许可'],
    ['AGPL-3.0-only', false, '禁止许可'],
  ] as const;

  assertResults(cases);
});
