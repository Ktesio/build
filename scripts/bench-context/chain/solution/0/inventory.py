def totals(events):
    result = {}
    for sku, delta in events:
        result[sku] = result.get(sku, 0) + delta
    return result
