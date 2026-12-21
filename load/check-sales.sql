SELECT
  (SELECT count(*) FROM seats WHERE event_id = :'event' AND state = 'sold') AS sold_seats,
  (SELECT count(*) FROM tickets t JOIN seats s ON s.id = t.seat_id WHERE s.event_id = :'event') AS tickets,
  (SELECT count(*) FROM (
     SELECT hs.seat_id FROM hold_seats hs
     JOIN holds h ON h.id = hs.hold_id
     WHERE h.event_id = :'event' AND h.status = 'confirmed'
     GROUP BY hs.seat_id HAVING count(*) > 1
   ) d) AS seats_sold_twice;
