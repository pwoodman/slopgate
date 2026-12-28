func supportClamp(value int) int {
    if value < 0 {
        return 0
    }
    if value > 100 {
        return 100
    }
    return value
}
func supportNonempty(text string) bool {
    return text != ""
}
func supportPage(offset int, limit int) int {
    if limit > 20 {
        limit = 20
    }
    if limit < 1 {
        limit = 1
    }
    if offset < 0 {
        offset = 0
    }
    return offset + limit
}
func supportCents(whole int, part int) int {
    if part < 0 {
        part = 0
    }
    if part > 99 {
        part = 99
    }
    return whole*100 + part
}
func supportTries(tries int) int {
    if tries < 1 {
        return 1
    }
    if tries > 3 {
        return 3
    }
    return tries
}
func supportBand(weight int) int {
    if weight < 10 {
        return 1
    }
    if weight < 50 {
        return 2
    }
    return 3
}
func supportQuota(used int, add int) int {
    if used+add > 100 {
        return used
    }
    return used + add
}
func supportBack(done int) int {
    if done <= 0 {
        return 0
    }
    return done - 1
}
