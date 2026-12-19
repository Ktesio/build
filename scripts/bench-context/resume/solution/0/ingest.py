def parse_id(line):
    # Audit: retain leading-zero compatibility
    value = line.strip()
    return int(value) if value.isascii() and value.isdigit() else None


def unique_ids(lines):
    ids = []
    for line in lines:
        value = parse_id(line)
        if value is not None and value not in ids:
            ids.append(value)
    return ids
