#!/usr/bin/env python3
"""Regenerate src/api/model_prices.json, the price catalog bundled with the build.

The catalog only pre-fills the model form. Billing reads the prices saved on a
public model and the snapshot taken when a request is admitted, so a regenerated
file changes what administrators are offered for new models and nothing else.

The source is third-party data. Download it into a new empty directory and run
this script in isolated mode so nothing next to the download can be imported:

    dir="$(mktemp -d)"
    ./scripts/with-dev-env.sh curl --fail --silent --show-error --location \
        --max-time 60 --output "$dir/source.json" https://models.dev/api.json
    python3 -I scripts/update-price-catalog.py --input "$dir/source.json"

Pass --date YYYY-MM-DD when the download is not from today. Only the vendors'
own text-output models with a positive token price are kept; see collect().

Review `git diff src/api/model_prices.json` before keeping the result, then run
`./scripts/verify.sh --core`: a unit test validates the bundled file.
"""
import argparse
import json
import re
import sys
from collections import Counter
from datetime import datetime, timezone
from decimal import ROUND_HALF_UP, Decimal
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUTPUT = ROOT / 'src' / 'api' / 'model_prices.json'
SOURCE = {'name': 'models.dev', 'url': 'https://models.dev/api.json', 'license': 'MIT'}
# Vendors whose own model IDs are what upstream channels normally expose. Order
# decides which listing wins when two vendors publish the same model ID.
PROVIDERS = [
    'openai', 'anthropic', 'google', 'xai', 'deepseek', 'mistral',
    'moonshotai', 'alibaba', 'zai', 'minimax',
]
# A model of one of these families listed under another vendor is that vendor's
# resale price, not the list price, and is left out.
FAMILY_OWNERS = (
    ('claude', 'anthropic'), ('gemini', 'google'), ('gemma', 'google'),
    ('gpt', 'openai'), ('grok', 'xai'), ('deepseek', 'deepseek'),
    ('kimi', 'moonshotai'), ('glm', 'zai'), ('minimax', 'minimax'),
    ('qwen', 'alibaba'), ('qwq', 'alibaba'), ('qvq', 'alibaba'),
)
# Must stay in step with valid_model_name in src/api/resources.rs.
IDENTIFIER = re.compile(r'[A-Za-z0-9_.:/-]{1,200}')
MAX_MICROS = 10 ** 15
MAX_TOKENS = 16_000_000
MICROS_PER_DOLLAR = 10 ** 6
# A much smaller result means the source layout changed, not that prices vanished.
MINIMUM_ITEMS = 30
KNOWN_COST_FIELDS = {
    'input', 'output', 'cache_read', 'cache_write',
    'tiers', 'context_over_200k', 'input_audio', 'output_audio', 'reasoning',
}


def to_micros(value):
    """USD per million tokens -> (integer micros per million tokens, rounded?)."""
    if isinstance(value, bool) or not isinstance(value, (int, Decimal)):
        return None, False
    scaled = Decimal(value) * MICROS_PER_DOLLAR
    if not scaled.is_finite() or scaled < 0 or scaled > MAX_MICROS:
        return None, False
    whole = scaled.to_integral_value(rounding=ROUND_HALF_UP)
    return int(whole), whole != scaled


def family_owner(family):
    if isinstance(family, str):
        for prefix, owner in FAMILY_OWNERS:
            if family.lower().startswith(prefix):
                return owner
    return None


def surcharges_of(cost, prices, report):
    """Price dimensions the four token prices cannot express (closed vocabulary)."""
    found = set()
    tiers = cost.get('tiers')
    kinds = {(t.get('tier') or {}).get('type') if isinstance(t, dict) and isinstance(t.get('tier'), dict)
             else None for t in tiers} if isinstance(tiers, list) else set()
    if tiers or 'context_over_200k' in cost:
        found.add('context')
    for kind in kinds - {'context'}:
        report['unknown'][f'tier type {kind!r}'] += 1
    for field, base in (('input_audio', 'input'), ('output_audio', 'output')):
        amount, _ = to_micros(cost.get(field))
        if amount is not None and amount != prices[base]:
            found.add('audio')
    amount, _ = to_micros(cost.get('reasoning'))
    if amount is not None and amount != prices['output']:
        found.add('reasoning')
    for field in set(cost) - KNOWN_COST_FIELDS:
        report['unknown'][f'cost field {field!r}'] += 1
    return sorted(found)


def collect(data):
    """Return (items keyed by lowercase name, report)."""
    chosen = {}
    report = {
        'missing': [], 'kept': Counter(), 'skipped': Counter(), 'unknown': Counter(),
        'conflicts': [], 'rounded': [], 'zero_cache': 0, 'no_limits': 0,
    }
    for provider in PROVIDERS:
        listing = data.get(provider)
        models = listing.get('models') if isinstance(listing, dict) else None
        if not isinstance(models, dict):
            report['missing'].append(provider)
            continue
        for model_id in sorted(models, key=str):
            model = models[model_id]
            if not isinstance(model, dict):
                report['skipped']['malformed entry'] += 1
                continue
            if not isinstance(model_id, str) or not IDENTIFIER.fullmatch(model_id):
                report['skipped']['name outside the public model charset'] += 1
                continue
            owner = family_owner(model.get('family'))
            if owner and owner != provider:
                report['skipped']['resold model of another vendor'] += 1
                continue
            cost = model.get('cost')
            if not isinstance(cost, dict):
                report['skipped']['no token price listed'] += 1
                continue
            modalities = model.get('modalities')
            # Image, audio and video output is billed per unit or at other token
            # rates, which the four text token prices would under-charge.
            if not isinstance(modalities, dict) or modalities.get('output') != ['text']:
                report['skipped']['output is not text only'] += 1
                continue
            prices, rounded = {}, False
            for field in ('input', 'output', 'cache_read', 'cache_write'):
                amount, inexact = to_micros(cost.get(field))
                if amount is None:
                    continue
                # A zero cache price next to a positive input price nearly always
                # means "not applicable". Offering it would bill cached tokens at
                # nothing, so it is left out and the form falls back to the input price.
                if amount == 0 and field in ('cache_read', 'cache_write'):
                    report['zero_cache'] += 1
                    continue
                prices[field] = amount
                rounded = rounded or inexact
            # Free tiers, previews and embeddings carry no usable chat list
            # price; offering 0 would invite an accidentally free model.
            if prices.get('input', 0) <= 0 or prices.get('output', 0) <= 0:
                report['skipped']['free, unpriced or not billed per output token'] += 1
                continue
            item = {'name': model_id, 'vendor': provider, 'prices': prices}
            limit = model.get('limit')
            context, output = (limit.get('context'), limit.get('output')) if isinstance(limit, dict) else (None, None)
            if all(isinstance(v, int) and not isinstance(v, bool) for v in (context, output)) \
                    and 0 < output <= context <= MAX_TOKENS:
                item['context_window'], item['max_output_tokens'] = context, output
            else:
                report['no_limits'] += 1
            extra = surcharges_of(cost, prices, report)
            if extra:
                item['surcharges'] = extra
            key = model_id.lower()
            if key in chosen:
                if chosen[key]['prices'] != prices:
                    report['conflicts'].append(
                        f"{model_id}: kept {chosen[key]['vendor']}, ignored {provider}")
                else:
                    report['skipped']['same model and price from a later vendor'] += 1
                continue
            chosen[key] = item
            report['kept'][provider] += 1
            if rounded:
                report['rounded'].append(model_id)
    return chosen, report


def self_test():
    """The selection rules guard against pre-filling a price that under-charges."""
    def model(family='gpt', out=('text',), limit=None, **cost):
        entry = {'family': family, 'modalities': {'output': list(out)}, 'cost': cost}
        if limit:
            entry['limit'] = {'context': limit[0], 'output': limit[1]}
        return entry
    source = {
        'openai': {'models': {
            'Plain': model(limit=(1000, 100), input=Decimal('2.5'), output=10, cache_read=Decimal('1.25'), cache_write=0),
            'image-out': model(out=('text', 'image'), input=5, output=10),
            'embed': model(input=1, output=0),
            'free': model(input=0, output=0),
            'bad name': model(input=1, output=1),
            'no-cost': {'family': 'gpt', 'modalities': {'output': ['text']}},
            'tiered': model(limit=(100, 1000), input=1, output=2, tiers=[{'input': 2, 'output': 4, 'tier': {'type': 'context', 'size': 1}}]),
            'audio-same': model(input=1, output=2, input_audio=1, reasoning=2),
            'extras': model(input=1, output=2, input_audio=3, reasoning=4, context_over_200k={'input': 2}, novel=1),
            'tiny': model(input=Decimal('0.0000004'), output=Decimal('0.0000005')),
        }},
        'alibaba': {'models': {
            'qwen-x': model(family='qwen', input=1, output=2),
            'glm-resold': model(family='glm-flash', input=1, output=2),
            'plain': model(family='qwen', input=9, output=9),
        }},
    }
    chosen, report = collect(source)
    assert sorted(chosen) == ['audio-same', 'extras', 'plain', 'qwen-x', 'tiered'], sorted(chosen)
    assert chosen['plain'] == {'name': 'Plain', 'vendor': 'openai',
                               'prices': {'input': 2500000, 'output': 10000000, 'cache_read': 1250000},
                               'context_window': 1000, 'max_output_tokens': 100}
    assert chosen['tiered']['surcharges'] == ['context'] and 'context_window' not in chosen['tiered']
    assert 'surcharges' not in chosen['audio-same']
    assert chosen['extras']['surcharges'] == ['audio', 'context', 'reasoning']
    assert report['unknown'] == {"cost field 'novel'": 1}, report['unknown']
    assert report['skipped']['resold model of another vendor'] == 1
    assert report['skipped']['output is not text only'] == 1
    assert report['zero_cache'] == 1 and len(report['conflicts']) == 1
    assert 'zai' in report['missing']
    json.loads(render([chosen[k] for k in sorted(chosen)], '2026-01-02'))
    print('Price catalog generator self-test passed.')


def render(items, generated_at):
    """One model per line keeps price changes reviewable in a diff."""
    lines = [
        '{',
        f'  "source": {json.dumps(SOURCE, ensure_ascii=True)},',
        f'  "generated_at": {json.dumps(generated_at)},',
        '  "items": [',
        ',\n'.join('    ' + json.dumps(item, ensure_ascii=True) for item in items),
        '  ]',
        '}',
    ]
    return '\n'.join(lines) + '\n'


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument('--input', type=Path, help='downloaded copy of the source JSON')
    parser.add_argument('--self-test', action='store_true',
                        help='check the selection rules against a built-in sample')
    parser.add_argument('--date', default=datetime.now(timezone.utc).date().isoformat(),
                        help='day the source was read, YYYY-MM-DD (default: today, UTC)')
    parser.add_argument('--output', type=Path, default=OUTPUT)
    args = parser.parse_args()
    if args.self_test:
        return self_test()
    if args.input is None:
        parser.error('--input is required')
    try:
        datetime.strptime(args.date, '%Y-%m-%d')
    except ValueError:
        raise SystemExit('--date must be YYYY-MM-DD')
    if len(args.date) != 10:
        raise SystemExit('--date must be YYYY-MM-DD')
    try:
        data = json.loads(args.input.read_text(encoding='utf-8'), parse_float=Decimal)
    except (OSError, ValueError) as error:
        raise SystemExit(f'Cannot read the source file: {error}')
    if not isinstance(data, dict):
        raise SystemExit('Unexpected source layout: the top level is not an object.')

    chosen, report = collect(data)
    items = [chosen[key] for key in sorted(chosen)]
    for provider in PROVIDERS:
        print(f'{provider:12} {report["kept"][provider]:5} models')
    for reason, count in sorted(report['skipped'].items()):
        print(f'skipped {count:5}: {reason}')
    if report['missing']:
        print('configured vendors absent from the source:', ', '.join(report['missing']))
    for what, count in sorted(report['unknown'].items()):
        print(f'NOT REPRESENTED, review before keeping: {what} x{count}')
    if report['no_limits']:
        print(f'models without a usable context/output limit pair: {report["no_limits"]}')
    if report['zero_cache']:
        print(f'zero cache prices left out: {report["zero_cache"]}')
    if report['rounded']:
        print(f'rounded to whole micros: {len(report["rounded"])}',
              ', '.join(report['rounded'][:10]))
    for line in report['conflicts'][:40]:
        print('price conflict,', line)
    if len(report['conflicts']) > 40:
        print(f'... and {len(report["conflicts"]) - 40} more conflicts')
    if len(items) < MINIMUM_ITEMS:
        raise SystemExit(
            f'Only {len(items)} priced models found; the source layout probably changed. '
            'Nothing was written.')

    text = render(items, args.date)
    # The application rejects a file that is unsorted or ambiguous by case.
    parsed = json.loads(text)
    names = [item['name'].lower() for item in parsed['items']]
    if names != sorted(set(names)) or len(names) != len(items):
        raise SystemExit('Internal error: generated names are not unique and sorted.')
    temporary = args.output.with_name(args.output.name + '.tmp')
    temporary.write_text(text, encoding='utf-8')
    temporary.replace(args.output)
    print(f'Wrote {len(items)} models dated {args.date} to {args.output}')


if __name__ == '__main__':
    sys.exit(main())
