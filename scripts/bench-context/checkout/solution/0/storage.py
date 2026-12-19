from urllib.parse import quote


def key(tenant, name):
    return "v2/" + quote(tenant.lower(), safe="") + "/" + quote(name, safe="")
