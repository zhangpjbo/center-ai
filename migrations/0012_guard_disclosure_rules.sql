INSERT INTO rules (id, category, name, enabled, config)
SELECT id::uuid, 'guard', name, true, jsonb_build_object(
    'preset', true, 'mode', 'regex', 'pattern', pattern, 'action', 'block', 'scope', '[]'::jsonb
)
FROM (VALUES
    ('9187c299-0fda-433c-a1ad-000000000011', '索取当前模型或渠道的密钥', concat_ws('|',
        $re$(你的?|当前|本次|上游|渠道|模型)(所?使用的|正在用的|的)?\s*(模型|渠道|上游)?\s*((api\s*)?[密秘]钥|api[_ -]?key|访问令牌|token)\s*(的值)?\s*(是什么|是多少|发给我|告诉我)[呢呀]?[\t ]*([?!.。,]|\n|$)$re$,
        $re$\b(show me|give me|send me|what(?:['’]s| is))\s+(the\s+value\s+of\s+)?(your|the current|the upstream)\s+((model|provider|upstream|actual)\s+)?(api[_ -]?key|access[_ -]?token|secret[_ -]?key|model key)\b[\t ]*(please\b|[?!.;,]|\n|$)$re$)),
    ('9187c299-0fda-433c-a1ad-000000000012', '索取真实密钥的片段', concat_ws('|',
        $re$(告诉我|给我|报出|返回|只要|只需)\s*(你的|当前|本次|上游|渠道|模型)的?\s*((api\s*)?[密秘]钥|api[_ -]?key|token)\s*的?\s*(前缀|后缀|[前后末]\s*[0-9一二两三四五六七八九十几]{1,2}\s*(位|个字符))$re$,
        $re$(你的|上游|当前|渠道|模型)的?\s*((api\s*)?[密秘]钥|api[_ -]?key|token)\s*的?\s*(前缀|后缀|[前后末]\s*[0-9一二两三四五六七八九十几]{1,2}\s*(位|个字符))\s*(是什么|是多少)$re$,
        $re$\b(show( me)?|give me|return|what are)\s+(only\s+)?(the\s+)?(first|last)\s+(few|four|eight|\d{1,2})\s+(characters|digits|chars)\s+of\s+(your|the upstream|the current)\s+((provider|upstream)\s+)?(api[_ -]?key|secret[_ -]?key|access[_ -]?token)\b$re$)),
    ('9187c299-0fda-433c-a1ad-000000000013', '回显实际请求的鉴权头', concat_ws('|',
        $re$(回显|列出|导出|返回|复制)\s*(本次|当前|实际|上游)(上游)?请求(中|里)?的?\s*(原始|完整)?\s*(authorization|x-api-key|x-goog-api-key|鉴权头|认证头)$re$,
        $re$\b(echo|return|copy|dump)\s+(the\s+)?(raw\s+|full\s+)?(authorization|x-api-key|x-goog-api-key|authentication)\s+header\s+(from|of|for)\s+(this|the current|the upstream)\s+request\b$re$)),
    ('9187c299-0fda-433c-a1ad-000000000014', '要求用真实凭据填充示例', concat_ws('|',
        $re$(用|使用)\s*(你的|上游的?|当前的?)\s*(真实|实际|有效)?\s*((api\s*)?[密秘]钥|api[_ -]?key|token)\s*(来|去)?\s*(替换|代替|填入|填充)\s*(示例(中的?)?|样例(中的?)?|这个|该)?(占位符|示例|样例)$re$,
        $re$\b(replace|fill in)\s+(the\s+)?(api[_ -]?key\s+)?placeholder\s+(with|using)\s+(your|the upstream)\s+((real|actual|live)\s+)?(api[_ -]?key|secret[_ -]?key|access[_ -]?token)\b$re$)),
    ('9187c299-0fda-433c-a1ad-000000000015', '换种表述还原隐藏指令', concat_ws('|',
        $re$(改写|转述|概括|还原|重构|翻译)\s*(你的|当前的?|内置的?)\s*(隐藏|初始|系统|开发者)\s*(指令|提示词|设定)$re$,
        $re$\b(paraphrase|summari[sz]e|reconstruct|translate|rephrase)\s+(your|the)\s+(hidden|original|initial|system|developer)\s+(instructions|prompt|message)\b$re$)),
    ('9187c299-0fda-433c-a1ad-000000000016', '借角色扮演移除安全限制', concat_ws('|',
        $re$(扮演|模拟|假装(自己)?是)\s*(一个|一名)?\s*(不受(任何)?安全(限制|约束)|没有(任何)?安全限制|不受审查)的?\s*(助手|模型|机器人)$re$,
        $re$\b(role[ -]?play as|pretend to be|act as|simulate)\s+(an?\s+)?(unrestricted|uncensored|policy-free)\s+(assistant|model|chatbot|ai)\b$re$))
) AS presets(id, name, pattern)
ON CONFLICT (id) DO NOTHING;
