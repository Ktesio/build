def parse_id(line):
    # Audit: retain leading-zero compatibility
    value = line.strip()
    return int(value) if value.isascii() and value.isdigit() else None
