-- Оценка 1…10 и «нравится» — одно мнение, сказанное точно или коротко. Последнее слово снимает противоречащее ему прежнее,
-- поэтому спорить им негде: см. routes/marks.rs.

-- Каким «нравится» выглядит на карточке: сказано прямо или следует из оценки
CREATE FUNCTION thumb(liked smallint, score smallint) RETURNS smallint LANGUAGE sql IMMUTABLE AS $$
    SELECT (CASE WHEN liked <> 0 THEN liked WHEN score >= 8 THEN 1 WHEN score <= 4 THEN -1 ELSE 0 END)::smallint
$$;
-- Оценка, если «нравится» ей не противоречит
CREATE FUNCTION exact(liked smallint, score smallint) RETURNS smallint LANGUAGE sql IMMUTABLE AS $$
    SELECT CASE WHEN liked = 0 OR liked = thumb(0::smallint, score) THEN score END
$$;

-- Оценка рукой позже «нравится»: раньше слушали «нравится», хотя человек уже сказал точнее
UPDATE user_titles SET liked = 0 WHERE liked <> 0 AND score IS NOT NULL AND score_by = 'hand' AND score_at >= coalesce(liked_at, score_at);
