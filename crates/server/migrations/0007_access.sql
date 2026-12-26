-- Доступ человека: какие медиатеки ему открыты и до какого возраста. NULL — без ограничений.
ALTER TABLE users ADD COLUMN library_ids uuid[], ADD COLUMN max_age int CHECK (max_age IN (0, 6, 12, 16, 18));

-- Метки разных стран — в годы. Незнакомая метка — NULL: при заданном возрасте такой тайтл скрыт.
CREATE FUNCTION age_years(label text) RETURNS int LANGUAGE sql IMMUTABLE AS $$
    -- «US:PG-13», «Rated R for violence» — так метку пишут в nfo
    WITH l AS (SELECT regexp_replace(regexp_replace(upper(trim(label)), '^(.*:|RATED )\s*', ''), ' FOR .*$', '') AS v),
         n AS (SELECT v, substring(v FROM '(?:^|\D)(\d{1,2})(?:\D|$)')::int AS years FROM l)
    SELECT CASE
        WHEN years IS NOT NULL THEN CASE WHEN years <= 21 THEN years END
        WHEN v ~ '^(G|TV-G|TV-Y|U|UC|TP|TOUS PUBLICS|AL|ALL|L|T)( .*)?$' THEN 0
        WHEN v ~ '^(PG|TV-PG)([ -].*)?$' THEN 10
        WHEN v ~ '^M( .*)?$' THEN 15
        WHEN v ~ '^(R\+?|TV-MA|MA)([ -].*)?$' THEN 17
        WHEN v ~ '^(RX|X|XXX)( .*)?$' THEN 18
    END FROM n
$$;
ALTER TABLE titles ADD COLUMN age int GENERATED ALWAYS AS (age_years(age_rating)) STORED;
