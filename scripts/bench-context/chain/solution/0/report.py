from inventory import totals


def shortages(events):
    return sorted((sku, -n) for sku, n in totals(events).items() if n < 0)
