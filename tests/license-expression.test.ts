import { test } from 'bun:test';
import { spawnSync } from 'node:child_process';
import { join } from 'node:path';

/**
 * C-01/C-07 负例与口径回归：真实执行 PowerShell 求值模块（pwsh 子进程），不是逻辑复刻。
 * scripts/license-web.ps1 的许可判定即调用同一模块，测试结论直接约束闸门行为。
 */

const MODULE_PATH = join(import.meta.dir, '..', 'scripts', 'license-expression.psm1');

const ALLOW = ['0BSD', 'Apache-2.0', 'ISC', 'MIT', 'MPL-2.0'];
const FORBIDDEN = ['GPL-', 'AGPL-', 'LGPL-', 'SSPL-', 'CC-BY-NC', 'CC-BY-SA'];
const UNRECOGNIZED = ['UNLICENSED', 'UNKNOWN', 'NONE'];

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
});
