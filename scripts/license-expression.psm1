#requires -Version 7.4
<#
.SYNOPSIS
    SPDX 许可表达式的通用求值模块：保留括号的递归下降求值，供 license-web.ps1 与负例测试共用。

.DESCRIPTION
    语法：Expr := Term(' OR ' Term)*；Term := Factor(' AND ' Factor)*；Factor := '(' Expr ')' | 叶子。
    求值口径（docs/third-party-notices.md §4 有书面记录）：
      - AND：全部分支通过才通过；
      - OR：任一分支通过即通过（双许可/多文件混杂按最宽松分支解释，C-07 保留的口径）；
      - forbidden（copyleft 红线）为硬拒绝：表达式任何位置的叶子命中 forbidden 前缀，
        整体即拒绝，不因 OR 的允许分支兜底放行——否则 `MIT AND (GPL-3.0-only OR MIT)` 这类
        含 copyleft 分支的括号表达式会绕过闸门（C-01 修复的核心）；
      - 叶子：命中 unrecognized 判失败；在 allow 内判通过；否则「未登记许可」判失败。
    运算符必须大写（OR / AND），大小写敏感，避免把 "GPL-3.0-or-later" 中的 or 误判为 OR。

.EXAMPLE
    $r = Test-LicenseExpression -Expression 'MIT AND (ISC OR Apache-2.0)' `
        -Allow @('MIT','ISC','Apache-2.0') -ForbiddenPrefixes @('GPL-') -Unrecognized @('UNLICENSED')
    $r.Pass  # $true
#>
function Test-LicenseExpression {
    [CmdletBinding()]
    [OutputType([pscustomobject])]
    param(
        [Parameter(Mandatory)]
        # F-01：允许空串绑定——包缺失 license 时 license-web.ps1 会传空表达式，
        # 让其走下方「许可缺失」失败路径逐包报错，而不是 Mandatory 绑定终止整个扫描。
        [AllowEmptyString()]
        [string]$Expression,

        [Parameter(Mandatory)]
        [AllowEmptyCollection()]
        [string[]]$Allow,

        [AllowEmptyCollection()]
        [string[]]$ForbiddenPrefixes = @(),

        [AllowEmptyCollection()]
        [string[]]$Unrecognized = @()
    )

    function New-Result([bool]$Pass, [string]$Reason) {
        return [pscustomobject]@{ Pass = $Pass; Reason = $Reason }
    }

    function Test-ForbiddenToken([string]$Token) {
        foreach ($prefix in $ForbiddenPrefixes) {
            if ($Token.StartsWith($prefix, [StringComparison]::OrdinalIgnoreCase)) { return $true }
        }
        return $false
    }

    function Test-LicenseLeaf([string]$Token) {
        $t = $Token.Trim()
        if ([string]::IsNullOrWhiteSpace($t)) {
            return New-Result $false '许可缺失（package.json 未声明 license）'
        }
        if ($Unrecognized -ccontains $t) {  # F-06：叶子按 SPDX 规范区分大小写（Ordinal）
            return New-Result $false "未识别/无许可声明（$t）"
        }
        if (Test-ForbiddenToken $t) {
            return New-Result $false "命中禁止许可 $t"
        }
        if ($Allow -ccontains $t) {  # F-06：allow 叶子大小写敏感（Ordinal），mit ≠ MIT
            return New-Result $true ''
        }
        return New-Result $false "未登记许可 $t"
    }

    # 按最外层括号深度为 0 处的关键字切分；关键字两侧必须有空格（SPDX 语法保证叶子不含空格）
    function Split-TopLevel([string]$Text, [string]$Keyword) {
        $needle = " $Keyword "
        $parts = [System.Collections.Generic.List[string]]::new()
        $depth = 0
        $start = 0
        $i = 0
        while ($i -lt $Text.Length) {
            $c = $Text[$i]
            if ($c -eq '(') { $depth++ }
            elseif ($c -eq ')') { $depth-- }
            elseif ($depth -eq 0 -and $i + $needle.Length -le $Text.Length -and
                    $Text.Substring($i, $needle.Length) -ceq $needle) {
                $parts.Add($Text.Substring($start, $i - $start).Trim())
                $i += $needle.Length
                $start = $i
                continue
            }
            $i++
        }
        $parts.Add($Text.Substring($start).Trim())
        return ,$parts
    }

    # F-02：整体被一对括号包裹时剥掉这一层并循环重试（((MIT)) 双层括号也要剥到叶子）；
    # 仅当首字符 '(' 且与之匹配的闭括号恰为末字符时才剥——(A) OR (B) 这类整体非单括号
    # 包裹的表达式绝不能剥，否则会吞掉顶层 OR（严禁全文剥括号）。
    function Remove-OuterParens([string]$Text) {
        $t = $Text.Trim()
        while ($t.StartsWith('(')) {
            $depth = 0
            $matchedEnd = -1
            for ($i = 0; $i -lt $t.Length; $i++) {
                if ($t[$i] -eq '(') { $depth++ }
                elseif ($t[$i] -eq ')') {
                    $depth--
                    if ($depth -eq 0) { $matchedEnd = $i; break }
                }
            }
            # 与首 '(' 配对的右括号不在末尾：外层括号只包住左段，后面还有内容，
            # 交由 Split-TopLevel 处理；括号不匹配（$matchedEnd = -1）则交给叶子判定报「未登记」。
            if ($matchedEnd -ne $t.Length - 1) { break }
            $t = $t.Substring(1, $t.Length - 2).Trim()
        }
        return $t
    }

    function Invoke-Evaluate([string]$Text) {
        $t = $Text.Trim()
        if ([string]::IsNullOrWhiteSpace($t)) {
            return New-Result $false '许可缺失（package.json 未声明 license）'
        }
        $t = Remove-OuterParens $t

        $orParts = Split-TopLevel $t 'OR'
        if ($orParts.Count -gt 1) {
            $last = $null
            foreach ($part in $orParts) {
                $r = Invoke-Evaluate $part
                if ($r.Pass) { return $r }
                $last = $r
            }
            return $last
        }

        $andParts = Split-TopLevel $t 'AND'
        if ($andParts.Count -gt 1) {
            foreach ($part in $andParts) {
                $r = Invoke-Evaluate $part
                if (-not $r.Pass) { return $r }
            }
            return New-Result $true ''
        }

        return Test-LicenseLeaf $t
    }

    $trimmed = $Expression.Trim()
    if ([string]::IsNullOrWhiteSpace($trimmed)) {
        return New-Result $false '许可缺失（package.json 未声明 license）'
    }

    # C-01 硬拒绝：先于表达式求值扫描全部叶子，任何位置命中 forbidden 即整体拒绝。
    # 叶子字符集与 SPDX 标识符一致（字母/数字/./-/+），括号与 AND/OR/WITH 等关键字自然成为分隔符。
    $leafPattern = '[A-Za-z0-9.\-+]+'
    foreach ($leaf in [regex]::Matches($trimmed, $leafPattern)) {
        if (Test-ForbiddenToken $leaf.Value) {
            return New-Result $false ("命中禁止许可 $($leaf.Value)（copyleft 红线：表达式任何位置出现即整体拒绝，不因 OR 兜底放行）")
        }
    }

    return Invoke-Evaluate $trimmed
}

Export-ModuleMember -Function Test-LicenseExpression
