def support_clamp(value):
    if value < 0:
        return 0
    if value > 100:
        return 100
    return value

def support_nonempty(text):
    return text is not None and len(text) > 0

def support_page(offset, limit):
    if limit > 20:
        limit = 20
    if limit < 1:
        limit = 1
    if offset < 0:
        offset = 0
    return offset + limit

def support_cents(whole, part):
    if part < 0:
        part = 0
    if part > 99:
        part = 99
    return whole * 100 + part

def support_tries(tries):
    if tries < 1:
        return 1
    if tries > 3:
        return 3
    return tries

def support_band(weight):
    if weight < 10:
        return 1
    if weight < 50:
        return 2
    return 3

def support_quota(used, add):
    if used + add > 100:
        return used
    return used + add

def support_back(done):
    if done <= 0:
        return 0
    return done - 1
